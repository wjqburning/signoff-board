use crate::{Error, NOW, Result};
use rusqlite::{Connection, TransactionBehavior, params};
use std::{collections::HashMap, path::Path};

// Entry n upgrades user_version from n to n + 1. Append new versions at the end.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("migrations/002-task-context.sql"),
    include_str!("migrations/003-release-claim.sql"),
    include_str!("migrations/004-task-archive.sql"),
    include_str!("migrations/005-task-source.sql"),
    include_str!("migrations/006-codex-launch.sql"),
    include_str!("migrations/007-projects.sql"),
    include_str!("migrations/008-task-planning.sql"),
    include_str!("migrations/009-task-relationships.sql"),
    include_str!("migrations/010-task-deadlines.sql"),
    include_str!("migrations/011-defects.sql"),
    include_str!("migrations/012-defect-lifecycle.sql"),
    include_str!("migrations/013-attachments.sql"),
    include_str!("migrations/014-task-plans.sql"),
    include_str!("migrations/015-edit-history.sql"),
    include_str!("migrations/016-task-tags.sql"),
    include_str!("migrations/017-planning.sql"),
    include_str!("migrations/018-agent-sessions.sql"),
    include_str!("migrations/019-task-comments.sql"),
    include_str!("migrations/020-task-lifecycle.sql"),
    include_str!("migrations/021-defect-matches.sql"),
    include_str!("migrations/022-git-links.sql"),
    include_str!("migrations/023-delivery-reviews.sql"),
    include_str!("migrations/024-delivery-environments.sql"),
    include_str!("migrations/025-environment-branches.sql"),
    include_str!("migrations/026-delivery-reports.sql"),
    include_str!("migrations/027-environment-observations.sql"),
    include_str!("migrations/028-agent-status.sql"),
    include_str!("migrations/029-agent-transfers.sql"),
    include_str!("migrations/030-task-inbox.sql"),
    include_str!("migrations/031-task-unblocks.sql"),
    include_str!("migrations/032-mcp-audit.sql"),
    include_str!("migrations/033-git-commits.sql"),
    include_str!("migrations/034-task-batches.sql"),
    include_str!("migrations/035-board-generation.sql"),
    include_str!("migrations/036-watchlist.sql"),
    include_str!("migrations/037-watch-snapshots.sql"),
    include_str!("migrations/038-watch-links.sql"),
    include_str!("migrations/039-remote-checks.sql"),
    include_str!("migrations/040-watch-decisions.sql"),
    include_str!("migrations/041-prompts.sql"),
    include_str!("migrations/042-agent-handoffs.sql"),
    include_str!("migrations/043-review-comments.sql"),
    include_str!("migrations/044-agent-efficiency-prompt.sql"),
];
pub(super) const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

pub(super) fn apply(connection: &mut Connection) -> Result<()> {
    // SQLite requires FK enforcement off outside the transaction when rebuilding
    // referenced tables. Validate the whole graph before committing the upgrade.
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    connection.pragma_update(None, "foreign_keys", false)?;
    let result = upgrade(connection);
    connection.pragma_update(None, "foreign_keys", true)?;
    result
}

fn upgrade(connection: &mut Connection) -> Result<()> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version < 0 {
        return Err(Error::Invalid(format!(
            "Invalid database schema version {version}."
        )));
    }
    if version > SCHEMA_VERSION {
        return Err(Error::Schema(version));
    }
    apply_steps(&tx, version as usize..MIGRATIONS.len())?;
    if version != SCHEMA_VERSION {
        if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
            return Err(Error::Invalid(
                "Foreign key check failed during upgrade.".into(),
            ));
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    tx.commit()?;
    Ok(())
}

fn apply_steps(tx: &Connection, steps: std::ops::Range<usize>) -> Result<()> {
    for index in steps {
        tx.execute_batch(MIGRATIONS[index])?;
        if index + 1 == 7 {
            migrate_v7_projects(tx)?;
        } else if index + 1 == 21 {
            crate::defects::matching::index_existing(tx)?;
        }
    }
    Ok(())
}

fn migrate_v7_projects(tx: &Connection) -> Result<()> {
    let legacy_rows: Vec<(i64, Option<String>, Option<String>)> = {
        let mut statement = tx.prepare(
            "SELECT id, project, repository FROM tasks
             WHERE project IS NOT NULL OR repository IS NOT NULL
             ORDER BY id DESC",
        )?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?
    };

    let mut by_name: HashMap<String, i64> = HashMap::new();
    let mut by_repo: HashMap<String, i64> = HashMap::new();
    let mut project_has_repo: HashMap<i64, bool> = HashMap::new();

    // Pass 1: migrate tasks with an explicit project name first.
    for (task_id, raw_name, raw_repo) in &legacy_rows {
        let Some(name) = raw_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let repo = raw_repo.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let name_key = name.to_lowercase();
        let project_id = if let Some(&existing_id) = by_name.get(&name_key) {
            if let Some(repository) = repo
                && !project_has_repo.get(&existing_id).copied().unwrap_or(false)
            {
                tx.execute(
                    "UPDATE projects SET repository = ?2 WHERE id = ?1",
                    params![existing_id, repository],
                )?;
                project_has_repo.insert(existing_id, true);
                by_repo
                    .entry(normalize_repository(repository))
                    .or_insert(existing_id);
            }
            existing_id
        } else {
            let id: i64 = tx.query_row(
                &format!(
                    "INSERT INTO projects (name, repository, default_branch, notes, created_at, updated_at)
                     VALUES (?1, ?2, NULL, '', {NOW}, {NOW}) RETURNING id"
                ),
                params![name, repo],
                |row| row.get(0),
            )?;
            by_name.insert(name_key, id);
            project_has_repo.insert(id, repo.is_some());
            if let Some(repository) = repo {
                by_repo
                    .entry(normalize_repository(repository))
                    .or_insert(id);
            }
            id
        };
        tx.execute(
            "UPDATE tasks SET project_id = ?2 WHERE id = ?1",
            params![task_id, project_id],
        )?;
    }

    // Pass 2: migrate tasks that only stored a repository path or URL without a project name.
    for (task_id, raw_name, raw_repo) in legacy_rows.iter().rev() {
        if raw_name
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        {
            continue;
        }
        let Some(repository) = raw_repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let repo_key = normalize_repository(repository);
        let project_id = if let Some(&existing_id) = by_repo.get(&repo_key) {
            existing_id
        } else {
            let base = derive_project_name(repository);
            let mut candidate = base.clone();
            let mut suffix = 2usize;
            while by_name.contains_key(&candidate.to_lowercase()) {
                candidate = format!("{base} ({suffix})");
                suffix += 1;
            }
            let id: i64 = tx.query_row(
                &format!(
                    "INSERT INTO projects (name, repository, default_branch, notes, created_at, updated_at)
                     VALUES (?1, ?2, NULL, '', {NOW}, {NOW}) RETURNING id"
                ),
                params![candidate, repository],
                |row| row.get(0),
            )?;
            by_name.insert(candidate.to_lowercase(), id);
            by_repo.insert(repo_key, id);
            id
        };
        tx.execute(
            "UPDATE tasks SET project_id = ?2 WHERE id = ?1",
            params![task_id, project_id],
        )?;
    }

    tx.execute_batch(
        "ALTER TABLE tasks DROP COLUMN project;
         ALTER TABLE tasks DROP COLUMN repository;",
    )?;
    Ok(())
}

fn normalize_repository(repository: &str) -> String {
    let trimmed = repository.trim().trim_end_matches('/');
    let without_git = trimmed
        .strip_suffix(".git")
        .or_else(|| trimmed.strip_suffix(".GIT"))
        .unwrap_or(trimmed);
    without_git.to_lowercase()
}

fn derive_project_name(repository: &str) -> String {
    let raw = if let Ok(url) = url::Url::parse(repository)
        && matches!(url.scheme(), "http" | "https")
    {
        url.path_segments()
            .and_then(|segments| segments.rev().find(|segment| !segment.is_empty()))
            .map(|segment| {
                segment
                    .strip_suffix(".git")
                    .or_else(|| segment.strip_suffix(".GIT"))
                    .unwrap_or(segment)
                    .to_owned()
            })
            .or_else(|| url.host_str().map(str::to_owned))
    } else {
        Path::new(repository)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    };
    let name = raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Project");
    name.chars().take(108).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Build the exact historical schema, including the Rust data migrations.
    fn legacy_database(version: u16) -> Result<Connection> {
        let mut db = Connection::open_in_memory()?;
        db.pragma_update(None, "foreign_keys", false)?;
        let tx = db.transaction()?;
        apply_steps(&tx, 0..usize::from(version))?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(db)
    }

    #[test]
    fn efficiency_prompt_upgrade_respects_reserved_global_names() -> Result<()> {
        let mut db = legacy_database(43)?;
        db.execute_batch(
            "INSERT INTO prompts(name,category,tags_json,body,author,archived)
             VALUES('agent 使用效率分析','自定义','[]','My analysis','Human',1)",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let count: i64 = db.query_row(
            "SELECT count(*) FROM prompts WHERE name='Agent 使用效率分析' COLLATE NOCASE",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(count, 1);
        assert!(
            db.prepare(
                "SELECT 1 FROM prompts WHERE name='agent 使用效率分析' AND body='My analysis'
             AND author='Human' AND archived=1 AND version=1"
            )?
            .exists([])?
        );
        Ok(())
    }

    #[test]
    fn review_upgrade_preserves_old_snapshots_and_orders_same_tick_comments() -> Result<()> {
        let mut db = legacy_database(42)?;
        db.execute_batch(
            r#"
            INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
                VALUES ('First','Notes','["Check"]','ready','now','now'),
                       ('Other','','["Check"]','ready','now','now');
            INSERT INTO task_events(task_id,kind,actor,note,created_at)
                VALUES (1,'agent_verification','Agent','old','now');
            INSERT INTO task_comments(task_id,body,created_at,request_id,request_hash)
                VALUES (1,'Before','now','a',randomblob(32)), (2,'Other','now','b',randomblob(32));
        "#,
        )?;
        let original: String = db.query_row(
            "SELECT verification_brief_json FROM task_events WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        db.execute_batch(
            "
            INSERT INTO task_events(task_id,kind,actor,note,created_at)
                VALUES (1,'agent_verification','Agent','new','now');
            INSERT INTO task_comments(task_id,body,created_at,request_id,request_hash)
                VALUES (1,'After','now','c',randomblob(32));
        ",
        )?;
        let read = |id: i64| {
            db.query_row(
                "SELECT verification_brief_json FROM task_events WHERE id=?1",
                [id],
                |row| row.get::<_, String>(0),
            )
        };
        assert_eq!(read(1)?, original);
        let snapshot: crate::VerificationBrief = serde_json::from_str(&read(2)?)?;
        assert_eq!(snapshot.last_comment_id, Some(1));
        assert_eq!(snapshot.description, "Notes");
        Ok(())
    }

    #[test]
    fn handoff_upgrade_versions_only_untouched_starters() -> Result<()> {
        let mut db = legacy_database(41)?;
        db.execute_batch("UPDATE prompts SET body='My prompt', version=2,author='Human' WHERE id=1;
            UPDATE prompts SET archived=1 WHERE id=2;
            UPDATE prompts SET favorite=1 WHERE id=3;
            INSERT INTO prompts(name,category,tags_json,body,author) VALUES('Local','开发','[]','Local body','Human');")?;
        let old: String = db.query_row("SELECT body FROM prompts WHERE id=3", [], |r| r.get(0))?;
        apply(&mut db)?;
        apply(&mut db)?;
        let count: i64 = db.query_row(
            "SELECT count(*) FROM prompts WHERE author='Signoff Board' AND version=2",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 17);
        for sql in [
            "SELECT 1 FROM prompts WHERE id=1 AND version=2 AND body='My prompt'",
            "SELECT 1 FROM prompts WHERE id=2 AND archived=1 AND version=1",
            "SELECT 1 FROM prompts WHERE id=3 AND favorite=1 AND body LIKE '%handoff%'",
            "SELECT 1 FROM prompts WHERE name='Local' AND version=1 AND body='Local body'",
        ] {
            assert!(db.prepare(sql)?.exists([])?);
        }
        assert!(
            db.prepare("SELECT 1 FROM prompt_history WHERE prompt_id=3 AND version=1 AND body=?1")?
                .exists([old])?
        );
        Ok(())
    }

    #[test]
    fn watchlist_upgrade_keeps_existing_sources_out_of_the_watchlist() -> Result<()> {
        let mut db = legacy_database(35)?;
        let url = "https://github.com/example/repo/issues/123";
        db.execute(
            "INSERT INTO tasks(title,description,criteria_json,status,source_url,created_at,updated_at)
             VALUES ('Existing','','[]','planned',?1,'now','now')",
            [url],
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert_eq!(
            db.query_row("SELECT source_url FROM tasks", [], |row| {
                row.get::<_, String>(0)
            })?,
            url
        );
        assert!(!db.prepare("SELECT 1 FROM watch_items")?.exists([])?);
        Ok(())
    }

    #[test]
    fn remote_checks_keep_github_ids_links_and_history() -> Result<()> {
        let mut db = legacy_database(38)?;
        db.execute_batch(
            "INSERT INTO watch_items(id,repository,number,is_pr,title,stage,relation,priority,reason)
             VALUES (11,'org/backend',10,1,'My PR','working','author',2,'Test');
             INSERT INTO watch_snapshots(watch_id,title,state,summary,observed_at,agent,checked_at,checked_by)
             VALUES (11,'Old PR','open','Evidence','2025-01-01T00:00:00Z','Scout','2025-01-01T00:00:00Z','Scout');
             INSERT INTO defects(title,description,created_at) VALUES('Test','','now');
             INSERT INTO watch_links(watch_id,defect_id) VALUES(11,last_insert_rowid());"
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert!(
            db.prepare(
                "SELECT 1 FROM watch_items w JOIN watch_snapshots s ON s.watch_id=w.id
             JOIN watch_links l ON l.watch_id=w.id WHERE w.id=11 AND w.provider='github'
             AND w.stage='working' AND s.summary='Evidence' AND s.checks='{}' AND s.decision_id IS NULL"
            )?
            .exists([])?
        );
        assert!(!db.prepare("SELECT 1 FROM watch_decisions")?.exists([])?);
        db.execute(
            "INSERT INTO watch_items(provider,repository,number,is_pr,title,stage,relation,priority,reason)
             VALUES ('codeup','org/backend',10,1,'MR','working','author',2,'Test')", [],
        )?;
        assert!(db.last_insert_rowid() > 11);
        Ok(())
    }

    #[test]
    fn watch_snapshot_upgrade_preserves_personal_records_without_inventing_checks() -> Result<()> {
        let mut db = legacy_database(36)?;
        db.execute(
            "INSERT INTO watch_items(repository,number,is_pr,title,stage,relation,priority,reason,favorite,archived,revision)
             VALUES ('org/repo',7,1,'Mine','waiting','author',2,'Review',1,1,'original')",
            [],
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert!(db.prepare(
            "SELECT 1 FROM watch_items WHERE title='Mine' AND stage='waiting' AND relation='author'
             AND priority=2 AND reason='Review' AND favorite=1 AND archived=1 AND revision='original'"
        )?.exists([])?);
        assert!(!db.prepare("SELECT 1 FROM watch_snapshots")?.exists([])?);
        Ok(())
    }

    #[test]
    fn batch_upgrade_leaves_subtask_proposals_alone() -> Result<()> {
        let mut db = legacy_database(33)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
             VALUES ('Parent','','[]','planned','now','now');
             INSERT INTO subtask_proposals(parent_id,agent,request_id,plan_json)
             VALUES(1,'Agent','existing',json_array(json_object('draft',json_object(
                'title','Child','description','','criteria',json_array()))));",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert!(crate::planning::proposal(&db, 1)?.is_some());
        assert!(
            !db.prepare("SELECT 1 FROM task_batch_proposals")?
                .exists([])?
        );
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn commit_upgrade_preserves_links_without_inferring_commits() -> Result<()> {
        let mut db = legacy_database(32)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
             VALUES ('Existing','','[]','planned','now','now');
             INSERT INTO task_git_links(task_id,repository,worktree,branch,base_sha)
             VALUES(1,'repo','tree','topic',lower(hex(randomblob(20))));",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let links = crate::git_links::list(&db, 1)?;
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].branch, "topic");
        assert!(links[0].commits.is_none());
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn audit_upgrade_preserves_tasks_without_inventing_past_writes() -> Result<()> {
        let mut db = legacy_database(31)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
             VALUES ('Legacy','','[]','planned','now','now');",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert_eq!(
            db.query_row("SELECT title FROM tasks", [], |r| r.get::<_, String>(0))?,
            "Legacy"
        );
        assert!(!db.prepare("SELECT 1 FROM mcp_audit")?.exists([])?);
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn tag_upgrade_starts_existing_tasks_without_tags() -> Result<()> {
        let mut db = legacy_database(15)?;
        db.execute_batch(
            r#"
            INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
            VALUES ('Legacy','','["test"]','ready','now','now');
        "#,
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let task = crate::task_by_id(&db, 1)?;
        assert_eq!(task.title, "Legacy");
        assert!(task.tags.is_empty());
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn preserves_sessions_and_only_renames_history_fields() -> Result<()> {
        let mut db = legacy_database(17)?;
        db.execute_batch(r#"
            INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at,codex_url,codex_launch_id)
              VALUES ('A','brief','["test"]','ready','now','now','codex://threads/0193bc53-78d1-7e9b-81dd-8628596d1e1b','linked'),
                     ('B','brief','["test"]','ready','now','now',NULL,'pending');
            INSERT INTO edit_history(task_id,actor,created_at,changes_json)
              VALUES (1,'Human','now','[{"field":"title","before":"codex_url","after":"title"},{"field":"codex_url","before":"","after":"codex_url"}]');
        "#)?;
        apply(&mut db)?;
        apply(&mut db)?;
        let sessions: String = db.query_row(
            "SELECT json_group_array(json_array(session_url,session_launch_id) ORDER BY id) FROM tasks",
            [], |r| r.get(0))?;
        assert_eq!(
            sessions,
            r#"[["codex://threads/0193bc53-78d1-7e9b-81dd-8628596d1e1b","linked"],[null,"pending"]]"#
        );
        let changes: String =
            db.query_row("SELECT changes_json FROM edit_history", [], |r| r.get(0))?;
        assert_eq!(
            changes,
            r#"[{"field":"title","before":"codex_url","after":"title"},{"field":"session_url","before":"","after":"codex_url"}]"#
        );
        Ok(())
    }

    #[test]
    fn comments_upgrade_keeps_existing_files_on_their_original_records() -> Result<()> {
        let mut db = legacy_database(18)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
               VALUES ('A','','[]','planned','now','now');
             INSERT INTO defects(title,description,created_at) VALUES ('B','','now');
             INSERT INTO attachments(task_id,name,content) VALUES (1,'a.log',X'01');
             INSERT INTO attachments(defect_id,name,content) VALUES (1,'b.log',X'02');",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let files: String = db.query_row(
            "SELECT json_group_array(json_array(id,task_id,defect_id,comment_id,hex(content)) ORDER BY id)
             FROM attachments", [], |r| r.get(0))?;
        assert_eq!(files, r#"[[1,1,null,null,"01"],[2,null,1,null,"02"]]"#);
        assert!(!db.prepare("SELECT 1 FROM task_comments")?.exists([])?);
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn lifecycle_upgrade_preserves_referenced_events_and_deleted_ids() -> Result<()> {
        let mut db = legacy_database(19)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
               VALUES ('Task','','[]','planned','now','now');
             INSERT INTO task_events(task_id,kind,actor,note,created_at)
               VALUES (1,'created','Human','','now');
             INSERT INTO task_comments(task_id,body,created_at,request_id,request_hash,event_id)
               VALUES (1,'Note','now','request',X'01',1);
             INSERT INTO attachments(task_id,name,content,comment_id)
               VALUES (1,'test.log',X'02',1);
             UPDATE sqlite_sequence SET seq=200 WHERE name IN ('tasks','task_events');",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert!(db.pragma_query_value(None, "foreign_keys", |row| row.get::<_, bool>(0))?);
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        assert!(
            db.prepare(
                "SELECT 1 FROM attachments a JOIN task_comments c ON a.comment_id=c.id
            JOIN task_events e ON c.event_id=e.id JOIN tasks t ON t.id=e.task_id
            WHERE t.title='Task' AND e.kind='created' AND c.body='Note' AND a.content=X'02'"
            )?
            .exists([])?
        );
        let count: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_sequence WHERE name IN ('tasks','task_events') AND seq=200",
            [], |r| r.get(0),
        )?;
        assert_eq!(count, 2);
        Ok(())
    }

    #[test]
    fn duplicate_index_is_populated_once_without_changing_reports() -> Result<()> {
        let mut db = legacy_database(20)?;
        db.execute_batch(
            "INSERT INTO defects(title,description,edit_revision,created_at)
             VALUES ('Test crash','at App.export (src/app.js:82)',3,'now'),('短','',0,'now');",
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let kinds: i64 = db.query_row(
            "SELECT count(DISTINCT kind) FROM defect_terms WHERE defect_id=1",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(kinds, 4);
        assert!(
            !db.prepare("SELECT 1 FROM defect_terms WHERE defect_id=2")?
                .exists([])?
        );
        let reports: (i64, i64) = db.query_row(
            "SELECT count(*),sum(edit_revision) FROM defects",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(reports, (2, 3));
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn git_upgrade_keeps_existing_branch_notes_unlinked() -> Result<()> {
        let mut db = legacy_database(21)?;
        db.execute_batch(
            "INSERT INTO projects(name, default_branch, created_at, updated_at)
               VALUES ('Demo', 'release', 'now', 'now');
             INSERT INTO tasks(title, description, criteria_json, status, project_id, branch, created_at, updated_at)
               VALUES ('Task', '', '[]', 'planned', 1, 'feat/sample', 'now', 'now');"
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let task = crate::task_by_id(&db, 1)?;
        assert_eq!(task.context.branch.as_deref(), Some("feat/sample"));
        let project = task.project.unwrap();
        assert_eq!(project.default_branch.as_deref(), Some("release"));
        assert!(project.target_environments.is_empty());
        assert!(crate::git_links::list(&db, 1)?.is_empty());
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn delivery_upgrade_preserves_old_verification_payloads() -> Result<()> {
        let mut db = legacy_database(22)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
               VALUES ('Existing', '', '[\"Check\"]', 'ready', 'now', 'now');",
        )?;
        let payload = r#"{"summary":"old","checks":[{"criterion":1,"passed":true,"evidence":"ok"}],"references":[]}"#;
        db.execute(
            "INSERT INTO task_events(task_id,kind,actor,note,data_json,created_at)
             VALUES (1,'agent_verification','Agent','old',?,'now')",
            [payload],
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let (raw, links): (String, Option<String>) = db.query_row(
            "SELECT data_json,delivery_reviews_json FROM task_events WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(raw, payload);
        assert!(links.is_none());
        let event = crate::latest_event_of_kind(&db, 1, "agent_verification")?.unwrap();
        assert!(event.delivery_environments.is_empty());
        assert!(event.verification.unwrap().deliveries.is_empty());
        assert_eq!(event.verification_brief.unwrap().title, "Existing");
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn environment_upgrade_preserves_verification_and_late_review() -> Result<()> {
        let mut db = legacy_database(23)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
               VALUES ('Existing', '', '[\"Check\"]', 'ready', 'now', 'now');",
        )?;
        let payload = r#"{
            "summary":"ok","checks":[{"criterion":1,"passed":true,"evidence":"ok"}],"references":[],
            "deliveries":[{
                "link_id":1,"source_branch":"feature/demo",
                "base_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "result_sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "feature_commits":[],"push_status":"pushed","dependencies":[],"outstanding_issues":[]
            }]
        }"#;
        let review = r#"{"1":"https://example.org/pull/8"}"#;
        db.execute(
            "INSERT INTO task_events(task_id,kind,actor,note,data_json,created_at,delivery_reviews_json)
             VALUES (1,'agent_verification','Agent','ok',?,'now',?)",
            [payload, review],
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert!(db.query_row(
            "SELECT data_json=? AND delivery_reviews_json=? AND delivery_environments_json IS NULL
             AND delivery_reports_json IS NULL FROM task_events WHERE id=1",
            [payload, review],
            |row| row.get::<_, bool>(0)
        )?);
        let event = crate::latest_event_of_kind(&db, 1, "agent_verification")?.unwrap();
        assert!(event.delivery_environments.is_empty());
        assert_eq!(
            event.verification.unwrap().deliveries[0]
                .review_url
                .as_deref(),
            Some("https://example.org/pull/8")
        );
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn environment_branch_upgrade_keeps_target_order_without_guessing_branches() -> Result<()> {
        let mut db = legacy_database(24)?;
        db.execute_batch(
            r#"INSERT INTO projects(name, default_branch, target_environments, created_at, updated_at)
               VALUES ('Demo','main','["测试","release"]','now','now');"#,
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let project = crate::project_by_id(&db, 1)?;
        assert_eq!(project.target_environments, ["测试", "release"]);
        assert_eq!(project.default_branch.as_deref(), Some("main"));
        assert!(project.environment_branches.is_empty());
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn delivery_reports_upgrade_preserves_environment_history() -> Result<()> {
        check_environment_upgrade(25)
    }

    #[test]
    fn environment_observations_upgrade_preserves_environment_history() -> Result<()> {
        check_environment_upgrade(26)
    }

    fn check_environment_upgrade(version: u16) -> Result<()> {
        let mut db = legacy_database(version)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at)
               VALUES ('Existing', '', '[\"Check\"]', 'ready', 'now', 'now');
             INSERT INTO task_events(task_id,kind,actor,note,created_at)
               VALUES (1,'created','Human','created','now');",
        )?;
        let data = r#"{"summary":"Checked","checks":[{"criterion":1,"passed":true,"evidence":"ok"}],
            "deliveries":[{"link_id":7,"source_branch":"feature/demo","feature_commits":[],
              "base_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
              "result_sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
              "dependencies":[],"outstanding_issues":[],"push_status":"pushed"}]}"#;
        let environments = r#"[{"link_id":7,"environment":"beta","revision":2,"actor":"Agent","updated_at":"now",
            "state":{"source_branch":"feature/demo","target_branch":"beta","push_status":"pushed",
            "target_base_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "merge_status":"merged","deployment_status":"deployed"}}]"#;
        db.execute(
            "INSERT INTO task_events(task_id,kind,actor,note,data_json,created_at,delivery_environments_json)
             VALUES (1,'agent_verification','Agent','Checked',?,'now',?)",
            [data, environments],
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM task_events WHERE delivery_reports_json IS NULL AND environment_observations_json IS NULL",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            2
        );
        assert!(db.query_row(
            "SELECT data_json=? AND delivery_environments_json=? FROM task_events WHERE id=2",
            [data, environments],
            |r| r.get::<_, bool>(0)
        )?);
        let event = crate::latest_event_of_kind(&db, 1, "agent_verification")?.unwrap();
        assert!(event.delivery_reports.is_empty());
        assert_eq!(event.delivery_environments[0].revision, 2);
        assert!(event.environment_observations.is_empty());
        for invalid in [
            "UPDATE task_events SET delivery_reports_json='[]' WHERE id=1",
            "UPDATE task_events SET delivery_reports_json='{}' WHERE id=2",
            "UPDATE task_events SET environment_observations_json='[]' WHERE id=1",
            "UPDATE task_events SET environment_observations_json='{}' WHERE id=2",
        ] {
            assert!(
                matches!(db.execute(invalid, []), Err(rusqlite::Error::SqliteFailure(e,_))
                if e.code == rusqlite::ErrorCode::ConstraintViolation)
            );
        }
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn rejects_unknown_versions_without_initializing_the_database() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        for version in [-1, SCHEMA_VERSION + 1] {
            db.pragma_update(None, "user_version", version)?;
            match apply(&mut db) {
                Err(Error::Schema(value)) => assert_eq!(value, version),
                Err(Error::Invalid(_)) => assert_eq!(version, -1),
                other => panic!("Unexpected result for version {version}: {other:?}"),
            }
            assert_eq!(
                db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
                version
            );
            let tables: i64 = db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type = 'table'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(tables, 0);
        }
        Ok(())
    }

    #[test]
    fn status_upgrade_keeps_old_progress_and_does_not_infer_a_handoff() -> Result<()> {
        let mut db = legacy_database(27)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at,session_launch_id,agent,claim_id)
               VALUES ('Old token','','[\"Check\"]','ready','now','now','token',NULL,NULL),
                      ('Old claim','','[\"Check\"]','in_progress','now','now',NULL,'Agent','claim');
             INSERT INTO task_events(task_id,kind,actor,note,created_at)
               VALUES (1,'created','human','',datetime('now')), (2,'progress','Agent','Testing',datetime('now'));"
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        let activity = crate::dashboard::activities(&db, &[1, 2])?;
        assert_eq!(activity.len(), 1);
        assert_eq!(activity[&2].state, crate::AgentState::Running);
        assert_eq!(activity[&2].note, "Testing");
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn transfer_upgrade_keeps_open_handoffs_and_existing_comments() -> Result<()> {
        let mut db = legacy_database(28)?;
        db.execute_batch(
            "INSERT INTO tasks(title,description,criteria_json,status,created_at,updated_at,session_launch_id)
               VALUES ('Waiting','','[\"Check\"]','ready','now','now','original');
             INSERT INTO pending_agent_launches(task_id,agent,created_at) VALUES (1,'Cursor','now');
             INSERT INTO task_comments(task_id,body,created_at,request_id,request_hash)
               VALUES (1,'Keep this comment','now','original',zeroblob(32));"
        )?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert!(!crate::task_by_id(&db, 1)?.requires_launch_id);
        assert!(
            db.prepare("SELECT 1 FROM pending_agent_launches WHERE task_id=1 AND agent='Cursor'")?
                .exists([])?
        );
        let notes = crate::comments::page(&db, 1, None)?;
        assert_eq!(notes.items[0].body, "Keep this comment");
        assert!(notes.items[0].previous_session_url.is_none());
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn inbox_upgrade_does_not_reclassify_existing_planning_tasks() -> Result<()> {
        let mut db = legacy_database(29)?;
        db.execute_batch(
            "INSERT INTO tasks (title,description,criteria_json,status,created_at,updated_at)
             VALUES ('Existing','','[]','planned','now','now');",
        )?;
        apply(&mut db)?;
        assert!(!crate::task_by_id(&db, 1)?.in_inbox);
        db.execute("INSERT INTO task_inbox VALUES (1)", [])?;
        apply(&mut db)?;
        assert!(crate::task_by_id(&db, 1)?.in_inbox);
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn unblock_upgrade_preserves_edges_without_guessing_past_transitions() -> Result<()> {
        let mut db = legacy_database(30)?;
        db.execute_batch(
            "INSERT INTO tasks (title,description,criteria_json,status,created_at,updated_at)
             VALUES ('Complete','','[]','done','now','now'),
                    ('Dependent','','[]','planned','now','now');
             INSERT INTO task_dependencies VALUES (2,1);",
        )?;
        apply(&mut db)?;
        assert!(
            db.prepare("SELECT 1 FROM task_dependencies WHERE task_id=2 AND blocker_id=1")?
                .exists([])?
        );
        assert!(!db.prepare("SELECT 1 FROM task_unblocks")?.exists([])?);
        db.execute("UPDATE tasks SET status='planned' WHERE id=1", [])?;
        db.execute("UPDATE tasks SET status='done' WHERE id=1", [])?;
        apply(&mut db)?;
        assert!(
            db.prepare("SELECT 1 FROM task_unblocks WHERE task_id=2 AND blocker_id=1")?
                .exists([])?
        );
        assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn failed_upgrade_rolls_back_before_retry() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        db.pragma_update(None, "user_version", 1)?;
        // Fail in the middle of v2, after some ALTER TABLE statements ran.
        db.execute_batch("ALTER TABLE tasks ADD COLUMN branch TEXT")?;
        assert!(matches!(apply(&mut db), Err(Error::Database(_))));
        assert_eq!(
            db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
            1
        );
        db.execute_batch("ALTER TABLE tasks DROP COLUMN branch")?;
        apply(&mut db)?;
        apply(&mut db)?;
        assert_eq!(
            db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
            SCHEMA_VERSION
        );
        Ok(())
    }
}
