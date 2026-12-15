use super::{Error, Result, Store};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::{fs::OpenOptions, io::Write, path::Path};

#[cfg(feature = "mcp")]
pub(crate) mod evidence;

const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 20 * 1024 * 1024;
const MAX_FILES: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: i64,
    pub name: String,
    pub size: usize,
    pub defect_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct Upload {
    pub name: String,
    pub data: String,
}

#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct AttachmentChanges {
    pub add: Vec<Upload>,
    pub remove: Vec<i64>,
}

pub(crate) enum Owner {
    Task(i64),
    Defect(i64),
}

impl Owner {
    fn ids(&self) -> (Option<i64>, Option<i64>) {
        match *self {
            Self::Task(id) => (Some(id), None),
            Self::Defect(id) => (None, Some(id)),
        }
    }
}

pub(crate) fn list(
    db: &Connection,
    task: Option<i64>,
    defect: Option<i64>,
) -> Result<Vec<Attachment>> {
    let mut statement = db.prepare(
        "SELECT id, name, length(content), defect_id FROM attachments
         WHERE comment_id IS NULL AND (task_id = ?1 OR defect_id = ?2) ORDER BY id",
    )?;
    let rows = statement.query_map(params![task, defect], |row| {
        Ok(Attachment {
            id: row.get(0)?,
            name: row.get(1)?,
            size: row.get::<_, u32>(2)? as usize,
            defect_id: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl AttachmentChanges {
    pub(crate) fn apply(self, tx: &Transaction<'_>, owner: Owner) -> Result<()> {
        if self.add.is_empty() && self.remove.is_empty() {
            return Ok(());
        }
        let (task, defect) = owner.ids();
        for id in self.remove {
            let removed = tx.execute(
                "DELETE FROM attachments WHERE id = ?1 AND comment_id IS NULL AND (task_id = ?2 OR defect_id = ?3)",
                params![id, task, defect],
            )?;
            if removed != 1 {
                return Err(Error::Conflict(
                    "Attachment is missing or belongs to a different record.",
                ));
            }
        }
        let existing = list(tx, task, defect)?;
        insert_files(tx, owner, None, &existing, self.add)
    }
}

pub(crate) fn insert_files(
    tx: &Transaction<'_>,
    owner: Owner,
    comment: Option<i64>,
    existing: &[Attachment],
    files: Vec<Upload>,
) -> Result<()> {
    let (task, defect) = owner.ids();
    if existing.len() + files.len() > MAX_FILES {
        return Err(Error::Conflict(
            "Each record can have up to 12 attachments.",
        ));
    }
    let mut total: usize = existing.iter().map(|file| file.size).sum();
    for file in files {
        let name = checked_name(&file.name)?;
        if file.data.len() > MAX_FILE_BYTES.div_ceil(3) * 4 {
            return Err(Error::Conflict("Each attachment must be 10 MB or smaller."));
        }
        let bytes = STANDARD
            .decode(file.data)
            .map_err(|_| Error::Conflict("Invalid attachment data."))?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err(Error::Conflict("Each attachment must be 10 MB or smaller."));
        }
        total += bytes.len();
        if total > MAX_TOTAL_BYTES {
            return Err(Error::Conflict("Attachments cannot exceed 20 MB in total."));
        }
        tx.execute("INSERT INTO attachments(task_id, defect_id, comment_id, name, content) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![task, defect, comment, name, bytes])?;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct AttachmentContent {
    pub data: String,
}

#[derive(Serialize)]
pub struct SavedAttachment {
    pub name: String,
}

impl Store {
    fn attachment(&self, id: i64, limit: usize) -> Result<(String, Vec<u8>)> {
        self.connect()?
            .query_row(
                "SELECT name, CASE WHEN length(content) > ?2 THEN substr(content, 1, ?2) ELSE content END
                 FROM attachments WHERE id = ?1",
                params![id, limit as i64],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Conflict("Attachment not found."))
    }

    pub fn read_attachment(&self, id: i64, limit: usize) -> Result<AttachmentContent> {
        let (_, bytes) = self.attachment(id, limit.min(MAX_FILE_BYTES))?;
        Ok(AttachmentContent {
            data: STANDARD.encode(bytes),
        })
    }

    pub fn export_attachment(&self, id: i64) -> Result<SavedAttachment> {
        let directory =
            dirs::download_dir().ok_or(Error::Conflict("Downloads folder unavailable."))?;
        let (name, bytes) = self.attachment(id, MAX_FILE_BYTES)?;
        save_copy(&directory, &name, &bytes)
    }
}

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 255
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        return Err(Error::Conflict("Invalid attachment name."));
    }
    Ok(name)
}

// The caller cannot specify a destination path. Never replace a user's existing download.
pub(crate) fn save_copy(directory: &Path, name: &str, bytes: &[u8]) -> Result<SavedAttachment> {
    let name = checked_name(name)?;
    for index in 0..1000 {
        let candidate = if index == 0 {
            name.to_owned()
        } else {
            let (stem, extension) = name
                .rsplit_once('.')
                .filter(|(stem, _)| !stem.is_empty())
                .map_or((name, String::new()), |(stem, ext)| {
                    (stem, format!(".{ext}"))
                });
            format!("{stem} ({index}){extension}")
        };
        let destination = directory.join(&candidate);
        let mut output = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
        {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        };
        if let Err(error) = output.write_all(bytes).and_then(|()| output.sync_all()) {
            std::fs::remove_file(destination)?;
            return Err(error.into());
        }
        return Ok(SavedAttachment { name: candidate });
    }
    Err(Error::Conflict(
        "Too many files with this name in Downloads.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DefectDraft, TaskAction, TaskContext, TaskEditOptions};

    fn upload(name: &str, bytes: &[u8]) -> AttachmentChanges {
        AttachmentChanges {
            add: vec![Upload {
                name: name.into(),
                data: STANDARD.encode(bytes),
            }],
            remove: vec![],
        }
    }

    #[test]
    fn defect_evidence_is_shared_but_only_the_owner_can_remove_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.sqlite3");
        let store = Store::open(&path).unwrap();
        let draft = || DefectDraft {
            title: "Crash".into(),
            description: String::new(),
            project_id: None,
            severity: None,
        };
        let report = store
            .create_defect(draft(), upload("崩溃.log", b"oops"))
            .unwrap();
        let defect_id = report.summary.id;
        let log = report.attachments[0].id;
        let mut invalid = upload("../bad", b"ignored");
        invalid.remove.push(log);
        assert!(
            store
                .edit_defect(defect_id, report.edit_revision, draft(), invalid)
                .is_err()
        );
        let before = store.get_defect(defect_id).unwrap();
        assert_eq!(before.edit_revision, report.edit_revision);
        assert_eq!(before.attachments[0].id, log);
        let task = store
            .convert_defect(defect_id, report.edit_revision)
            .unwrap();
        let edit = |attachments| {
            store.edit_task(
                task.id,
                task.edit_revision,
                None,
                None,
                TaskContext::default(),
                TaskEditOptions {
                    attachments,
                    ..TaskEditOptions::default()
                },
            )
        };
        assert!(
            edit(AttachmentChanges {
                remove: vec![log],
                add: vec![]
            })
            .is_err()
        );
        let updated = edit(upload("proof.bin", &[0, 255, 42])).unwrap();
        let reopened = Store::open(&path).unwrap();
        let detail = reopened.detail(task.id, None).unwrap();
        assert_eq!(detail.attachments.len(), 2);
        assert_eq!(detail.attachments[0].defect_id, Some(defect_id));
        assert_eq!(detail.attachments[1].defect_id, None);
        let proof = detail.attachments[1].id;
        assert_eq!(reopened.read_attachment(proof, 3).unwrap().data, "AP8q");
        assert_eq!(reopened.read_attachment(proof, 1).unwrap().data, "AA==");
        let started = reopened
            .advance_task(task.id, updated.edit_revision, TaskAction::Start)
            .unwrap();
        reopened
            .advance_task(task.id, started.edit_revision, TaskAction::Complete)
            .unwrap();
        let archived = reopened
            .archive_task(
                task.id,
                reopened.detail(task.id, None).unwrap().task.edit_revision,
            )
            .unwrap();
        assert_eq!(reopened.detail(task.id, None).unwrap().attachments.len(), 2);
        reopened
            .delete_archived_task(task.id, archived.edit_revision)
            .unwrap();
        assert!(reopened.read_attachment(proof, 3).is_err());
        assert_eq!(
            reopened.get_defect(defect_id).unwrap().attachments[0].id,
            log
        );
        assert_eq!(reopened.read_attachment(log, 4).unwrap().data, "b29wcw==");
    }

    #[test]
    fn invalid_upload_rolls_back_record_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("board.sqlite3")).unwrap();
        let create = |attachments| {
            store.create_defect(
                DefectDraft {
                    title: "Crash".into(),
                    description: String::new(),
                    project_id: None,
                    severity: None,
                },
                attachments,
            )
        };
        let mut bad = upload("first.log", b"first");
        bad.add.push(Upload {
            name: "second.log".into(),
            data: "invalid!".into(),
        });
        assert!(create(bad).is_err());
        assert!(
            create(AttachmentChanges {
                add: (0..=MAX_FILES)
                    .map(|_| Upload {
                        name: "file".into(),
                        data: String::new()
                    })
                    .collect(),
                remove: vec![],
            })
            .is_err()
        );
        assert!(
            store
                .list_defects(crate::DefectQuery {
                    status: Some(crate::DefectStatus::NeedsReview),
                    ..Default::default()
                })
                .unwrap()
                .items
                .is_empty()
        );
        let count: i64 = store
            .connect()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM attachments", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn export_never_overwrites_or_leaves_downloads() {
        let dir = tempfile::tempdir().unwrap();
        assert!(save_copy(dir.path(), "../outside.log", b"text").is_err());
        let first = save_copy(dir.path(), "test.log", b"one").unwrap();
        let next = save_copy(dir.path(), "test.log", b"two").unwrap();
        assert_eq!(next.name, "test (1).log");
        assert_eq!(std::fs::read(dir.path().join(first.name)).unwrap(), b"one");
        assert_eq!(std::fs::read(dir.path().join(next.name)).unwrap(), b"two");
    }
}
