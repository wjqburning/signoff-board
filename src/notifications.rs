//! Desktop-only delivery state lives beside the board, outside of its shared task data.
use super::{DuePeriod, Result, Store};
use rusqlite::{Connection, named_params};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Review,
    Defect,
    Due,
    Quiet,
}

#[derive(Default, Serialize, Deserialize)]
struct Checkpoint {
    enabled: bool,
    event_id: i64,
    defect_id: i64,
    date: String,
    due: Vec<i64>,
    #[serde(default)]
    quiet_events: Vec<i64>,
}

fn high_water(connection: &Connection) -> Result<(i64, i64)> {
    // AUTOINCREMENT sequences never move back when the last archived task is deleted.
    Ok(connection.query_row(
        "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name='task_events'), 0),
                coalesce((SELECT seq FROM sqlite_sequence WHERE name='defects'), 0)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

impl Store {
    fn notification_file(&self) -> PathBuf {
        self.path.with_added_extension("notifications.json")
    }

    fn read_checkpoint(&self) -> Result<Checkpoint> {
        match fs::read(self.notification_file()) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Checkpoint::default()),
            Err(e) => Err(e.into()),
        }
    }

    // Serialize competing app instances without locking the task database during OS calls.
    fn notification_lock(&self) -> Result<fs::File> {
        let file = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.notification_file().with_added_extension("lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn save_checkpoint(&self, state: &Checkpoint) -> Result<()> {
        let path = self.notification_file();
        let temporary = path.with_added_extension(uuid::Uuid::new_v4().to_string());
        let mut file = fs::File::create_new(&temporary)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec(state)?)?;
            file.sync_all()?;
            fs::rename(&temporary, path)?;
            Ok(())
        })();
        if result.is_err()
            && let Err(error) = fs::remove_file(temporary)
        {
            eprintln!("Could not remove temporary notification state: {error}");
        }
        result
    }

    pub fn notification_settings(&self, enabled: Option<bool>) -> Result<bool> {
        let Some(enabled) = enabled else {
            return Ok(self.read_checkpoint()?.enabled);
        };
        let _guard = self.notification_lock()?;
        let mut state = self.read_checkpoint()?;
        if state.enabled != enabled {
            if enabled {
                // Subscribe to new submissions and reports, not the backlog.
                (state.event_id, state.defect_id) = high_water(&self.connect()?)?;
            }
            state.enabled = enabled;
            self.save_checkpoint(&state)?;
        }
        Ok(state.enabled)
    }

    pub fn deliver_notifications(
        &self,
        mut send: impl FnMut(Alert, i64) -> Result<()>,
    ) -> Result<()> {
        if !self.notification_file().try_exists()? {
            return Ok(());
        }
        let _guard = self.notification_lock()?;
        let mut state = self.read_checkpoint()?;
        if !state.enabled {
            return Ok(());
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let (event_id, defect_id) = high_water(&tx)?;
        let reviews = if event_id > state.event_id {
            tx.query_row(
                "SELECT count(*) FROM tasks
                WHERE status = 'in_review' AND archived_at IS NULL AND latest_verification_id > ?1",
                [state.event_id],
                |r| r.get::<_, i64>(0),
            )?
        } else {
            0
        };
        let defects = if defect_id > state.defect_id {
            tx.query_row(
                "SELECT count(*) FROM defect_overview WHERE id > ?1 AND status = 'needs_review'",
                [state.defect_id],
                |r| r.get::<_, i64>(0),
            )?
        } else {
            0
        };
        let today: String = tx.query_row("SELECT date('now','localtime')", [], |r| r.get(0))?;
        if today != state.date {
            state.date = today;
            state.due.clear();
        }
        let due_query = format!(
            "SELECT t.id FROM tasks t WHERE {} AND t.id NOT IN (SELECT value FROM json_each(:sent))
             ORDER BY t.id LIMIT 100",
            DuePeriod::DueToday.filter()
        );
        let due = tx.prepare(&due_query)?
            .query_map(
                named_params! { ":selection": &state.date, ":sent": serde_json::to_string(&state.due)? },
                |r| r.get::<_, i64>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // A progress event starts a new quiet interval. Human edits do not reset it.
        let quiet = tx
            .prepare(
                "SELECT e.id FROM tasks t JOIN task_events e ON e.id=(
            SELECT id FROM task_events WHERE task_id=t.id ORDER BY id DESC LIMIT 1)
            WHERE t.status='in_progress' AND t.agent IS NOT NULL
              AND datetime(e.created_at)<=datetime('now','-1 hour') ORDER BY e.id",
            )?
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tx.commit()?;

        if quiet != state.quiet_events {
            let count = quiet
                .iter()
                .filter(|id| state.quiet_events.binary_search(id).is_err())
                .count();
            if count > 0 {
                send(Alert::Quiet, count as i64)?;
            }
            state.quiet_events = quiet;
            self.save_checkpoint(&state)?;
        }

        // Record each accepted batch before trying the next one. Failed deliveries
        // leave their cursor unchanged for the next poll.
        if event_id != state.event_id {
            if reviews > 0 {
                send(Alert::Review, reviews)?;
            }
            state.event_id = event_id;
            self.save_checkpoint(&state)?;
        }
        if defect_id != state.defect_id {
            if defects > 0 {
                send(Alert::Defect, defects)?;
            }
            state.defect_id = defect_id;
            self.save_checkpoint(&state)?;
        }
        if !due.is_empty() {
            send(Alert::Due, due.len() as i64)?;
            state.due.extend(due);
            self.save_checkpoint(&state)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardChanges, CriterionResult, Decision, DefectDraft, Error, Verification};
    use uuid::Uuid;

    #[test]
    fn quiet_alerts_follow_agent_events_once_per_interval() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path().join("quiet.sqlite3"))?;
        let task = store.create("stalled", "", vec!["test".into()])?;
        let claim = Uuid::new_v4().to_string();
        store.claim(task.id, "Agent", &claim)?;
        store.notification_settings(Some(true))?;
        for _ in 0..2 {
            store.deliver_notifications(|_, _| panic!("fresh activity"))?;
            store.connect()?.execute(
                "UPDATE task_events SET created_at=datetime('now','-61 minutes') WHERE task_id=?",
                [task.id],
            )?;
            let mut sent = Vec::new();
            store.deliver_notifications(|kind, count| {
                sent.push((kind, count));
                Ok(())
            })?;
            assert_eq!(sent, [(Alert::Quiet, 1)]);
            store.deliver_notifications(|_, _| panic!("duplicate"))?;
            store.progress(task.id, &claim, &Uuid::new_v4().to_string(), "working")?;
        }
        Ok(())
    }

    #[test]
    fn subscription_skips_history_retries_failed_batches_and_survives_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("alerts.sqlite3");
        let store = Store::open(&path)?;
        let report = || {
            store.create_defect(
                DefectDraft {
                    title: "Defect".into(),
                    description: "Evidence".into(),
                    project_id: None,
                    severity: None,
                },
                Default::default(),
            )
        };
        let task = store.create("Agent task", "", vec!["Check".into()])?;
        let submit = || -> Result<_> {
            let claim = Uuid::new_v4().to_string();
            store.claim(task.id, "Codex", &claim)?;
            store.verify(
                task.id,
                &claim,
                &Uuid::new_v4().to_string(),
                Verification {
                    files: vec![],
                    commits: vec![],
                    tests: vec![],
                    summary: "Passed".into(),
                    checks: vec![CriterionResult {
                        criterion: 1,
                        passed: true,
                        evidence: "Tested".into(),
                    }],
                    references: vec![],
                },
            )
        };
        report()?;
        let old = submit()?;
        assert!(!store.notification_settings(None)?);
        store.deliver_notifications(|_, _| panic!("disabled"))?;
        store.notification_settings(Some(true))?;
        store.deliver_notifications(|_, _| panic!("historical events"))?;
        store.review(
            task.id,
            old.latest_verification_id.unwrap(),
            Decision::Return,
            "Retry",
        )?;
        submit()?;
        report()?;
        report()?;
        let due = store.create("Due", "", vec!["Check".into()])?;
        let today = store
            .connect()?
            .query_row("SELECT date('now','localtime')", [], |r| {
                r.get::<_, String>(0)
            })?;
        store.edit_task_card(
            due.id,
            due.edit_revision,
            CardChanges {
                priority: None,
                due_date: Some(Some(today)),
            },
        )?;
        let mut sent = Vec::new();
        let failure = store.deliver_notifications(|kind, count| {
            if kind == Alert::Defect {
                return Err(Error::Conflict("Unavailable"));
            }
            sent.push((kind, count));
            Ok(())
        });
        assert!(matches!(failure, Err(Error::Conflict("Unavailable"))));
        let reopened = Store::open(&path)?;
        reopened.deliver_notifications(|kind, count| {
            sent.push((kind, count));
            Ok(())
        })?;
        assert_eq!(
            sent,
            [(Alert::Review, 1), (Alert::Defect, 2), (Alert::Due, 1)]
        );
        reopened.deliver_notifications(|_, _| panic!("duplicate batch"))?;
        reopened.notification_settings(Some(false))?;
        report()?;
        store.notification_settings(Some(true))?;
        store.deliver_notifications(|_, _| panic!("disabled period or repeated due reminder"))?;
        Ok(())
    }
}
