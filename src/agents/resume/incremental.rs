//! Keep only field digests in the MCP process. A cursor identifies a particular
//! read, not a mutable "last read" shared by all agents watching the task.
use super::{ChangeCursor, CommentPreview, Context, NextStep, RECENT};
use crate::{Error, Page, Result};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

const CAPACITY: usize = 128;
const EXPIRED: Error = Error::Conflict(
    "Unknown or expired resume cursor. Call get_resume_context without since for a full refresh.",
);
type Fields = Map<String, Value>;
type Fingerprints = BTreeMap<String, [u8; 32]>;

#[derive(Default)]
pub struct ResumeHistory {
    entries: Mutex<VecDeque<(String, Arc<Snapshot>)>>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) position: ChangeCursor,
    task: Fingerprints,
    details: Fingerprints,
}

#[derive(Serialize)]
pub struct Response {
    resume_cursor: String,
    next_step: NextStep,
    #[serde(flatten)]
    body: Body,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Body {
    Full {
        change_cursor: ChangeCursor,
        task: Fields,
        #[serde(flatten)]
        details: Fields,
        recent_comments: Page<CommentPreview>,
    },
    Incremental {
        changes: Fields,
        has_more: bool,
    },
}

impl ResumeHistory {
    pub(super) fn lookup(&self, key: &str) -> Result<Arc<Snapshot>> {
        self.entries
            .lock()
            .map_err(|_| Error::Conflict("Cannot read resume history."))?
            .iter()
            .find(|(cursor, _)| cursor == key)
            .map(|(_, snapshot)| Arc::clone(snapshot))
            .ok_or(EXPIRED)
    }

    fn remember(&self, snapshot: Snapshot) -> Result<String> {
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| Error::Conflict("Cannot update resume history."))?;
        if let Some(index) = entries
            .iter()
            .position(|(_, existing)| **existing == snapshot)
        {
            let entry = entries.remove(index).expect("index from this queue");
            entries.push_back(entry);
        } else {
            if entries.len() == CAPACITY {
                entries.pop_front();
            }
            entries.push_back((uuid::Uuid::new_v4().to_string(), Arc::new(snapshot)));
        }
        Ok(entries.back().expect("just inserted").0.clone())
    }

    pub(super) fn response(
        &self,
        context: Context,
        previous: Option<&Snapshot>,
    ) -> Result<Response> {
        let Context {
            mut position,
            task,
            details,
            step,
            comments,
        } = context;
        let mut task = fields(task)?;
        let mut details = fields(details)?;
        let task_hashes = fingerprints(&task)?;
        let detail_hashes = fingerprints(&details)?;
        let body = if let Some(before) = previous {
            retain_changes(&mut task, &task_hashes, &before.task);
            retain_changes(&mut details, &detail_hashes, &before.details);
            if !task.is_empty() {
                details.insert("task".into(), Value::Object(task));
            }
            let mut has_more = false;
            if let Some(last) = comments.last() {
                has_more = last.id < position.comment_id;
                position.comment_id = last.id;
                details.insert("new_comments".into(), serde_json::to_value(comments)?);
            }
            Body::Incremental {
                changes: details,
                has_more,
            }
        } else {
            Body::Full {
                change_cursor: position.clone(),
                task,
                details,
                recent_comments: Page::from_rows(comments, RECENT, |comment| comment.id),
            }
        };
        let resume_cursor = self.remember(Snapshot {
            position,
            task: task_hashes,
            details: detail_hashes,
        })?;
        Ok(Response {
            resume_cursor,
            next_step: step,
            body,
        })
    }
}

// Compare the serialized contract so optional fields, project settings, Git
// links, blockers and time-dependent activity don't depend on a task revision.
fn fields(value: impl Serialize) -> Result<Fields> {
    match serde_json::to_value(value)? {
        Value::Object(map) => Ok(map),
        _ => Err(Error::Conflict("Expected a resume context object.")),
    }
}

fn fingerprints(fields: &Fields) -> Result<Fingerprints> {
    let mut encoded = Vec::new();
    fields
        .iter()
        .map(|(key, value)| {
            encoded.clear();
            serde_json::to_writer(&mut encoded, value)?;
            Ok((key.clone(), Sha256::digest(&encoded).into()))
        })
        .collect()
}

fn retain_changes(fields: &mut Fields, current: &Fingerprints, previous: &Fingerprints) {
    fields.retain(|key, _| previous.get(key) != current.get(key));
    // Task omits some absent values on full reads. Make removals explicit.
    for key in previous.keys().filter(|key| !current.contains_key(*key)) {
        fields.insert(key.clone(), Value::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Store, agents::resume::ResumeQuery};

    #[test]
    fn restart_or_eviction_requires_a_full_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("tasks.sqlite3")).unwrap();
        let task = store
            .create("Task", "Long description", vec!["Check".into()])
            .unwrap();
        let query = |since| ResumeQuery {
            task_id: task.id,
            claim_id: None,
            since,
        };
        let history = ResumeHistory::default();
        let full = history.read(&store, query(None)).unwrap();
        let key = full.resume_cursor;
        let restarted = ResumeHistory::default();
        let expired = |history: &ResumeHistory| {
            let error = history
                .read(&store, query(Some(key.clone())))
                .err()
                .unwrap();
            assert!(
                error
                    .to_string()
                    .contains("get_resume_context without since")
            );
        };
        expired(&restarted);
        let refreshed = restarted.read(&store, query(None)).unwrap();
        assert_ne!(refreshed.resume_cursor, key);
        let original = history.lookup(&key).unwrap();
        for version in 0..CAPACITY {
            history
                .remember(Snapshot {
                    position: original.position.clone(),
                    task: BTreeMap::from([(
                        "title".into(),
                        Sha256::digest(version.to_le_bytes()).into(),
                    )]),
                    details: BTreeMap::new(),
                })
                .unwrap();
        }
        expired(&history);
    }
}
