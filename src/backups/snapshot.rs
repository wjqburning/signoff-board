use crate::{Error, Result, Store, migrations::SCHEMA_VERSION};
use rusqlite::{Connection, TransactionBehavior};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

#[derive(Debug, Serialize)]
pub struct Counts {
    projects: i64,
    tasks: i64,
    defects: i64,
    attachments: i64,
    watch_items: i64,
    prompts: i64,
}

// Only accept standalone SQLite snapshots. A read-only immutable attachment cannot
// create journal files beside a user's import or follow a different database's WAL.
fn attach(db: &Connection, path: &Path) -> Result<()> {
    let mut uri =
        url::Url::from_file_path(path).map_err(|_| Error::Conflict("Invalid backup path."))?;
    uri.set_query(Some("mode=ro&immutable=1"));
    db.pragma_update(None, "trusted_schema", false)?;
    db.execute("ATTACH DATABASE ?1 AS incoming", [uri.as_str()])?;
    Ok(())
}

fn validate(db: &Connection) -> Result<Counts> {
    let version: i64 = db.query_row("PRAGMA incoming.user_version", [], |r| r.get(0))?;
    // Check both directions, including triggers and views. Never install schema
    // or execute migrations supplied by an import.
    let different: bool = db.query_row(
        "WITH live AS (SELECT type,name,sql FROM main.sqlite_schema WHERE name NOT GLOB 'sqlite_*'),
              saved AS (SELECT type,name,sql FROM incoming.sqlite_schema WHERE name NOT GLOB 'sqlite_*')
         SELECT EXISTS(SELECT * FROM live EXCEPT SELECT * FROM saved)
             OR EXISTS(SELECT * FROM saved EXCEPT SELECT * FROM live)",
        [], |r| r.get(0),
    )?;
    if version != SCHEMA_VERSION || different {
        return Err(Error::Conflict(
            "Choose a Signoff Board backup from the same database version.",
        ));
    }
    let integrity: String = db.query_row("PRAGMA incoming.integrity_check", [], |r| r.get(0))?;
    if integrity != "ok"
        || db
            .prepare("PRAGMA incoming.foreign_key_check")?
            .exists([])?
    {
        return Err(Error::Conflict("The backup failed its integrity check."));
    }
    crate::watchlist::validate_watch_snapshots(db)?;
    crate::prompts::validate_snapshot(db)?;
    if db
        .prepare(
            "SELECT 1 FROM incoming.watch_snapshots s
             JOIN incoming.watch_decisions d ON s.decision_id=d.id WHERE s.watch_id<>d.watch_id",
        )?
        .exists([])?
    {
        return Err(Error::Conflict("The backup failed its integrity check."));
    }
    let mut tasks = db.prepare("SELECT criteria_json,source_url FROM incoming.tasks")?;
    let mut rows = tasks.query([])?;
    while let Some(row) = rows.next()? {
        serde_json::from_str::<Vec<String>>(&row.get::<_, String>(0)?)?;
        if let Some(url) = row.get::<_, Option<String>>(1)? {
            crate::source::SourceLink::parse(&url)?;
        }
    }
    let mut tags = db.prepare(
        "SELECT json_group_array(name ORDER BY name) FROM incoming.task_tags GROUP BY task_id",
    )?;
    for row in tags.query_map([], |row| crate::tags::read(row, 0))? {
        let names = row?;
        if crate::tags::normalize(names.clone())? != names {
            return Err(Error::Conflict("The backup failed its integrity check."));
        }
    }
    let mut projects =
        db.prepare("SELECT target_environments, environment_branches FROM incoming.projects")?;
    let mut rows = projects.query([])?;
    while let Some(row) = rows.next()? {
        let mut names: Vec<String> = crate::projects::read_project_json(row, 0)?;
        let mut branches = crate::projects::read_project_json(row, 1)?;
        crate::git_links::validate_environments(&mut names, &mut branches)?;
    }
    let mut commits = db.prepare(
        "SELECT base_sha, commits_json FROM incoming.task_git_links WHERE commits_json IS NOT NULL",
    )?;
    let mut rows = commits.query([])?;
    while let Some(row) = rows.next()? {
        let snapshot: crate::git_links::commits::Snapshot =
            serde_json::from_str(&row.get::<_, String>(1)?)?;
        snapshot.validate(&row.get::<_, String>(0)?)?;
    }
    crate::planning::batches::validate_backup(db)?;
    let mut plans = db.prepare("SELECT plan_json FROM incoming.subtask_proposals")?;
    for plan in plans.query_map([], |r| r.get::<_, String>(0))? {
        crate::planning::PlanKind::Subtasks.validate(serde_json::from_str(&plan?)?)?;
    }
    let mut templates =
        db.prepare("SELECT name,description,criteria_json FROM incoming.task_templates")?;
    let mut rows = templates.query([])?;
    while let Some(row) = rows.next()? {
        crate::TaskDraft {
            title: row.get(0)?,
            description: row.get(1)?,
            criteria: serde_json::from_str(&row.get::<_, String>(2)?)?,
        }
        .validated(false)?;
    }
    let mut links = db.prepare("SELECT previous_session_url FROM incoming.task_comments WHERE previous_session_url IS NOT NULL")?;
    for link in links.query_map([], |row| row.get::<_, String>(0))? {
        crate::agents::validate_session_url(&link?)?;
    }
    let mut edits =
        db.prepare("SELECT id, actor, created_at, changes_json FROM incoming.edit_history")?;
    for edit in edits.query_map([], crate::history::read_edit)? {
        edit?;
    }
    let mut events = db.prepare(&format!(
        "SELECT {} FROM incoming.task_events WHERE kind='agent_verification'
         OR (kind IN ('progress', 'claimed', 'manual_started') AND data_json IS NOT NULL)",
        crate::EVENT_COLUMNS
    ))?;
    for event in events.query_map([], crate::read_event)? {
        let mut event = event?;
        if event.progress_state.is_some() {
            continue;
        }
        if let Some(snapshot) = event.execution_snapshot {
            snapshot.validated(event.kind == "claimed")?;
            continue;
        }
        let verification = event
            .verification
            .as_mut()
            .ok_or(Error::Conflict("The backup contains invalid task data."))?;
        verification.normalize()?;
        crate::delivery::reports::validate_records(
            &event.delivery_reports,
            verification,
            &event.actor,
        )?;
        crate::delivery::environments::validate_records(
            &mut event.delivery_environments,
            verification,
        )?;
        crate::delivery::updates::validate_observations(
            &mut event.environment_observations,
            verification,
            &event.delivery_environments,
            &event.actor,
        )?;
        let criteria = event
            .verification_criteria
            .ok_or(Error::Conflict("The backup contains invalid task data."))?;
        verification.validate_criteria(criteria.len())?;
    }
    let invalid: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM incoming.tasks t
            WHERE t.latest_verification_id IS NOT NULL AND NOT EXISTS (
                SELECT 1 FROM incoming.task_events e WHERE e.id=t.latest_verification_id
                AND e.task_id=t.id AND e.kind='agent_verification'))
          OR EXISTS(SELECT 1 FROM incoming.task_comments c
              LEFT JOIN incoming.task_events e ON e.id=c.event_id
              LEFT JOIN incoming.edit_history h ON h.id=c.edit_id
              LEFT JOIN incoming.task_comments r ON r.id=c.reply_id
              WHERE (c.event_id IS NOT NULL AND e.task_id IS NOT c.task_id)
                 OR (c.edit_id IS NOT NULL AND h.task_id IS NOT c.task_id)
                 OR (c.reply_id IS NOT NULL AND r.task_id IS NOT c.task_id))
          OR EXISTS(SELECT 1 FROM incoming.attachments a
              JOIN incoming.task_comments c ON a.comment_id=c.id WHERE a.task_id IS NOT c.task_id)",
        [],
        |r| r.get(0),
    )?;
    if invalid {
        return Err(Error::Conflict("The backup contains invalid task data."));
    }
    Ok(db.query_row(
        "SELECT (SELECT count(*) FROM incoming.projects), (SELECT count(*) FROM incoming.tasks),
                (SELECT count(*) FROM incoming.defects), (SELECT count(*) FROM incoming.attachments),
                (SELECT count(*) FROM incoming.watch_items), (SELECT count(*) FROM incoming.prompts)",
        [], |r| Ok(Counts {
            projects: r.get(0)?, tasks: r.get(1)?, defects: r.get(2)?, attachments: r.get(3)?, watch_items: r.get(4)?, prompts: r.get(5)?,
        }),
    )?)
}

pub(super) fn inspect_import(store: &Store, path: &Path) -> Result<Counts> {
    // A copied live WAL database can pass integrity_check despite
    // missing recent commits in its separate -wal file.
    let mut header = [0; 20];
    File::open(path)?.read_exact(&mut header).map_err(|error| {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            super::INVALID
        } else {
            error.into()
        }
    })?;
    if header[18..] != [1, 1] {
        return Err(Error::Conflict(
            "Import a standalone SQLite snapshot exported from Settings.",
        ));
    }
    inspect(store, path)
}

pub(super) fn inspect(store: &Store, path: &Path) -> Result<Counts> {
    let db = store.connect()?;
    attach(&db, path)?;
    validate(&db)
}

pub(super) fn save(store: &Store, path: &Path) -> Result<()> {
    let filename = path
        .to_str()
        .ok_or(Error::Conflict("Invalid backup path."))?;
    // SQLite reads a committed snapshot including WAL pages; a file copy would not.
    store
        .connect()?
        .execute("VACUUM main INTO ?1", [filename])?;
    inspect(store, path)?;
    Ok(())
}

pub(super) fn revision(db: &Connection) -> Result<i64> {
    Ok(db.query_row("PRAGMA main.data_version", [], |r| r.get(0))?)
}

pub(super) fn restore(
    db: &mut Connection,
    path: &Path,
    expected: i64,
    safety: impl FnOnce() -> Result<String>,
) -> Result<String> {
    attach(db, path)?;
    validate(db)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if revision(&tx)? != expected {
        return Err(Error::Conflict(
            "Board data changed. Preview the backup again.",
        ));
    }
    // Hold the writer reservation from the pre-restore snapshot through commit.
    // Existing desktop and MCP connections continue using the same live file.
    let saved = safety()?;
    // Project timestamps must advance past both the replaced and the incoming versions.
    let project_version: Option<String> = tx.query_row(
        &format!("SELECT {} FROM (
            SELECT max(updated_at) AS updated_at FROM (
                SELECT updated_at FROM main.projects UNION ALL SELECT updated_at FROM incoming.projects
            )
        )", crate::NEXT_PROJECT_UPDATE),
        [],
        |row| row.get(0),
    )?;
    let last_revision: i64 = tx.query_row(
        "SELECT max(coalesce((SELECT max(edit_revision) FROM tasks),0),
                    coalesce((SELECT max(edit_revision) FROM defects),0))",
        [],
        |r| r.get(0),
    )?;
    tx.execute_batch(
        "DELETE FROM main.board_generation;
         INSERT INTO main.board_generation(id) VALUES(1);
         DELETE FROM main.watch_links;
         DELETE FROM main.watch_snapshots;
         DELETE FROM main.watch_decisions;
         DELETE FROM main.watch_items;
         INSERT INTO main.watch_items SELECT * FROM incoming.watch_items;
         INSERT INTO main.watch_decisions SELECT * FROM incoming.watch_decisions;
         INSERT INTO main.watch_snapshots SELECT * FROM incoming.watch_snapshots;
         UPDATE main.watch_items SET revision = lower(hex(randomblob(16)));
         DELETE FROM main.mcp_audit;
         INSERT INTO main.mcp_audit SELECT * FROM incoming.mcp_audit;
         DELETE FROM main.pending_agent_launches;
         DELETE FROM main.task_templates;
         DELETE FROM main.recurrences;
         DELETE FROM main.task_batch_proposals;
         DELETE FROM main.subtask_proposals;
         DELETE FROM main.task_comments;
         DELETE FROM main.edit_history;
         DELETE FROM main.attachments;
         DELETE FROM main.task_dependencies;
         DELETE FROM main.task_unblocks;
         DELETE FROM main.task_parents;
         DELETE FROM main.task_git_links;
         DELETE FROM main.task_inbox;
         DELETE FROM main.task_tags;
         DELETE FROM main.defect_terms;
         DELETE FROM main.defects;
         DELETE FROM main.task_events;
         DELETE FROM main.tasks;
         DELETE FROM main.prompt_history;
         DELETE FROM main.prompts;
         DELETE FROM main.projects;
         INSERT INTO main.projects SELECT * FROM incoming.projects;
         INSERT INTO main.prompts SELECT * FROM incoming.prompts;
         INSERT INTO main.prompt_history SELECT * FROM incoming.prompt_history;
         UPDATE main.prompts SET revision=lower(hex(randomblob(16)));
         INSERT INTO main.tasks SELECT * FROM incoming.tasks;
         INSERT INTO main.task_git_links SELECT * FROM incoming.task_git_links;
         -- Pending launches belong to the original board state, not the restored one.
         UPDATE main.tasks SET session_launch_id = NULL
           WHERE session_url IS NULL AND session_launch_id IS NOT NULL;
         INSERT INTO main.task_templates SELECT * FROM incoming.task_templates;
         INSERT INTO main.recurrences SELECT * FROM incoming.recurrences;
         INSERT INTO main.task_batch_proposals SELECT * FROM incoming.task_batch_proposals;
         INSERT INTO main.subtask_proposals SELECT * FROM incoming.subtask_proposals;
         INSERT INTO main.task_inbox SELECT * FROM incoming.task_inbox;
         INSERT INTO main.task_tags SELECT * FROM incoming.task_tags;
         INSERT INTO main.task_events SELECT * FROM incoming.task_events;
         INSERT INTO main.defects SELECT * FROM incoming.defects;
         INSERT INTO main.watch_links SELECT * FROM incoming.watch_links;
         INSERT INTO main.defect_terms SELECT * FROM incoming.defect_terms;
         INSERT INTO main.task_parents SELECT * FROM incoming.task_parents;
         INSERT INTO main.task_dependencies SELECT * FROM incoming.task_dependencies;
         INSERT INTO main.task_unblocks SELECT * FROM incoming.task_unblocks;
         INSERT INTO main.edit_history SELECT * FROM incoming.edit_history;
         INSERT INTO main.task_comments SELECT * FROM incoming.task_comments ORDER BY id;
         INSERT INTO main.attachments SELECT * FROM incoming.attachments;

         -- Do not reuse identifiers deleted on either side of the restore.
         INSERT INTO main.sqlite_sequence(name,seq)
           SELECT name,seq FROM incoming.sqlite_sequence WHERE name NOT IN (SELECT name FROM main.sqlite_sequence);
         UPDATE main.sqlite_sequence AS s SET seq=max(seq,coalesce(
           (SELECT i.seq FROM incoming.sqlite_sequence i WHERE i.name=s.name),0));"
    )?;
    // Reject outstanding edits from views which still contain pre-restore records.
    if let Some(version) = project_version {
        tx.execute("UPDATE main.projects SET updated_at=?1", [version])?;
    }
    for table in ["tasks", "defects"] {
        tx.execute(
            &format!("UPDATE main.{table} SET edit_revision=max(edit_revision,?1)+1"),
            [last_revision],
        )?;
    }
    if tx.prepare("PRAGMA main.foreign_key_check")?.exists([])? {
        return Err(Error::Conflict("The backup failed its integrity check."));
    }
    tx.commit()?;
    Ok(saved)
}
