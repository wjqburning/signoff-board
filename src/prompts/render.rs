use super::{STALE, read};
use crate::{Error, Result, Store};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RenderRequest {
    prompt_id: i64,
    revision: String,
    project_id: Option<i64>,
    task_id: Option<i64>,
    defect_id: Option<i64>,
    /// Supply only unresolved variables. Values are literal text.
    #[serde(default)]
    values: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct Rendered {
    pub text: Option<String>,
    pub missing: Vec<String>,
    pub project_id: Option<i64>,
}

// Process only template tokens. Braces inside task descriptions or user values stay literal.
fn substitute(body: &str, mut value: impl FnMut(&str) -> Result<String>) -> Result<String> {
    let mut rest = body;
    let mut out = String::new();
    while let Some((before, tail)) = rest.split_once("{{") {
        let Some((raw, after)) = tail.split_once("}}") else {
            return Err(Error::Conflict("Unclosed prompt variable."));
        };
        let key = raw.trim();
        if key.is_empty()
            || key.chars().count() > 64
            || !key
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err(Error::Conflict("Invalid prompt variable."));
        }
        out.push_str(before);
        out.push_str(&value(key)?);
        if out.len() > 256_000 {
            return Err(Error::Conflict("Rendered prompt is too long."));
        }
        rest = after;
    }
    out.push_str(rest);
    if out.chars().count() > 64_000 {
        return Err(Error::Conflict("Rendered prompt is too long."));
    }
    Ok(out)
}

pub(super) fn variables(body: &str) -> Result<Vec<String>> {
    let mut keys = Vec::<String>::new();
    substitute(body, |key| {
        if !keys.iter().any(|v| v == key) {
            if keys.len() >= 32 {
                return Err(Error::Conflict("Use at most 32 prompt variables."));
            }
            keys.push(key.to_owned());
        }
        Ok(String::new())
    })?;
    Ok(keys)
}

fn bind_project(scope: &mut Option<i64>, id: Option<i64>) -> Result<()> {
    if let Some(id) = id {
        if scope.is_some_and(|existing| existing != id) {
            return Err(Error::Conflict(
                "Prompt and selected records must belong to the same project.",
            ));
        }
        *scope = Some(id);
    }
    Ok(())
}

impl Store {
    pub fn render_prompt(&self, req: RenderRequest) -> Result<Rendered> {
        self.render_with_repository(req).map(|(result, _)| result)
    }

    pub(super) fn render_with_repository(
        &self,
        req: RenderRequest,
    ) -> Result<(Rendered, Option<String>)> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let prompt = read(&tx, req.prompt_id, None)?;
        if prompt.summary.archived || prompt.summary.revision != req.revision {
            return Err(STALE);
        }
        let mut scope = prompt.summary.project_id;
        bind_project(&mut scope, req.project_id)?;
        let mut data = BTreeMap::<&str, String>::new();
        let mut unassigned = false;
        if let Some(id) = req.task_id {
            let project = tx
                .query_row(
                    "SELECT project_id,title,description,criteria_json,branch FROM tasks WHERE id=?1",
                    [id],
                    |r| {
                        data.insert("task.id", id.to_string());
                        data.insert("task.title", r.get(1)?);
                        data.insert("task.description", r.get(2)?);
                        if let Some(branch) = r.get::<_, Option<String>>(4)? {
                            data.insert("task.branch", branch);
                        }
                        let criteria: Vec<String> = serde_json::from_str(&r.get::<_, String>(3)?)
                            .map_err(|e| crate::column_error(3, e))?;
                        data.insert("task.criteria", crate::markdown::numbered_criteria(&criteria));
                        r.get::<_, Option<i64>>(0)
                    },
                )
                .optional()?
                .ok_or(Error::NotFound(id))?;
            unassigned |= project.is_none();
            bind_project(&mut scope, project)?;
        }
        if let Some(id) = req.defect_id {
            let project = tx
                .query_row(
                    "SELECT project_id,title,description FROM defects WHERE id=?1",
                    [id],
                    |r| {
                        data.insert("defect.id", id.to_string());
                        data.insert("defect.title", r.get(1)?);
                        data.insert("defect.description", r.get(2)?);
                        r.get::<_, Option<i64>>(0)
                    },
                )
                .optional()?
                .ok_or(Error::DefectNotFound(id))?;
            unassigned |= project.is_none();
            bind_project(&mut scope, project)?;
        }
        let mut repository = None;
        if let Some(id) = scope {
            if unassigned {
                return Err(Error::Conflict(
                    "Prompt and selected records must belong to the same project.",
                ));
            }
            tx.query_row(
                "SELECT name,repository,default_branch FROM projects WHERE id=?1",
                [id],
                |r| {
                    data.insert("project.id", id.to_string());
                    data.insert("project.name", r.get(0)?);
                    if let Some(repo) = r.get::<_, Option<String>>(1)? {
                        if std::path::Path::new(&repo).is_absolute() {
                            data.insert("project.path", repo.clone());
                        }
                        data.insert("project.repository", repo.clone());
                        repository = Some(repo);
                    }
                    if let Some(branch) = r.get(2)? {
                        data.insert("project.base_branch", branch);
                    }
                    Ok(())
                },
            )
            .optional()?
            .ok_or(Error::ProjectNotFound(id))?;
        }
        data.retain(|_, val| !val.trim().is_empty());
        for (key, value) in &req.values {
            if !prompt.variables.contains(key)
                || data.contains_key(key.as_str())
                || matches!(key.as_str(), "task.id" | "defect.id" | "project.id")
            {
                return Err(Error::Conflict("Supply only missing prompt variables."));
            }
            crate::optional(value, "Variable", 16000)?;
            if !value.trim().is_empty() {
                data.insert(key, value.clone());
            }
        }
        let missing: Vec<_> = prompt
            .variables
            .into_iter()
            .filter(|key| !data.contains_key(key.as_str()))
            .collect();
        let text = if missing.is_empty() {
            Some(substitute(&prompt.body, |key| {
                data.get(key)
                    .cloned()
                    .ok_or(Error::Conflict("Missing prompt value."))
            })?)
        } else {
            None
        };
        Ok((
            Rendered {
                text,
                missing,
                project_id: scope,
            },
            repository,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_variables_are_unique_and_values_are_literal() -> Result<()> {
        let template = "{{ task.id }} {{说明}} {{task.id}}";
        assert_eq!(variables(template)?, ["task.id", "说明"]);
        assert_eq!(
            substitute(template, |key| Ok(if key == "task.id" {
                "7"
            } else {
                "{{task.id}}"
            }
            .to_owned()))?,
            "7 {{task.id}} 7"
        );
        assert!(variables("{{}}").is_err());
        assert!(variables("{{broken").is_err());
        assert!(variables("{{ x + y }}").is_err());
        assert!(variables(&(0..33).map(|i| format!("{{{{v{i}}}}}")).collect::<String>()).is_err());
        assert!(substitute("{{a}}", |_| Ok("x".repeat(64_001))).is_err());
        Ok(())
    }
}
