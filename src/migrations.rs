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
];
pub(super) const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

pub(super) fn apply(connection: &mut Connection) -> Result<()> {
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
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        tx.execute_batch(sql)?;
        if index + 1 == 7 {
            migrate_v7_projects(&tx)?;
        }
    }
    if version != SCHEMA_VERSION {
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    tx.commit()?;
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

    #[test]
    fn preserves_sessions_and_only_renames_history_fields() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        for sql in &MIGRATIONS[..17] {
            db.execute_batch(sql)?;
        }
        db.execute_batch(r#"
            PRAGMA user_version = 17;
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
