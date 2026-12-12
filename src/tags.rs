use crate::{Error, Result, column_error};
use rusqlite::{Connection, Row, Transaction, params};
use std::collections::BTreeMap;

pub(super) fn normalize(tags: Vec<String>) -> Result<Vec<String>> {
    // SQLite NOCASE folds ASCII only. Keep the original spelling for display.
    let mut names = BTreeMap::new();
    for tag in tags {
        let name = tag.trim();
        if name.is_empty()
            || name.chars().count() > 32
            || name.contains([',', '，'])
            || name.chars().any(char::is_control)
        {
            return Err(Error::Invalid(
                "Tags must be 1–32 characters without commas or control characters.".into(),
            ));
        }
        names
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| name.to_owned());
    }
    if names.len() > 20 {
        return Err(Error::Invalid("A task can have up to 20 tags.".into()));
    }
    Ok(names.into_values().collect())
}

pub(super) fn replace(tx: &Transaction<'_>, id: i64, tags: &[String]) -> Result<()> {
    tx.execute("DELETE FROM task_tags WHERE task_id = ?1", [id])?;
    if !tags.is_empty() {
        tx.execute(
            "INSERT INTO task_tags(task_id, name)
             SELECT ?1, coalesce((SELECT name FROM task_tags WHERE name = tag.value LIMIT 1), tag.value)
             FROM json_each(?2) AS tag",
            params![id, serde_json::to_string(tags)?],
        )?;
    }
    Ok(())
}

pub(super) fn read(row: &Row<'_>, index: usize) -> rusqlite::Result<Vec<String>> {
    serde_json::from_str(&row.get::<_, String>(index)?).map_err(|error| column_error(index, error))
}

pub(super) fn list(db: &Connection, project: Option<i64>) -> Result<Vec<String>> {
    let mut stmt = db.prepare(
        "SELECT DISTINCT name FROM task_tags
         WHERE ?1 IS NULL OR task_id IN (SELECT id FROM tasks WHERE project_id = ?1)
         ORDER BY name",
    )?;
    Ok(stmt
        .query_map([project], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
