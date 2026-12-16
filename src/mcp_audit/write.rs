use crate::{NOW, Result, Store};
use rusqlite::{Connection, params};
use std::sync::{Arc, LazyLock};

#[derive(Debug)]
pub struct Operation {
    id: String,
    tool: String,
    client: String,
}

impl Store {
    pub fn for_mcp_write(&self, operation: &Arc<Operation>) -> Self {
        Self {
            path: self.path.clone(),
            audit: Some(Arc::clone(operation)),
        }
    }
}

pub enum Target {
    Call,
    Task(i64),
    Batch(Vec<i64>),
    Project(i64),
    Defect(i64),
}

// Display names are untrusted too. Suppress labels containing UUIDs, including
// compact UUIDs, before they enter the persistent audit table.
fn label(expression: &str) -> String {
    let pattern = "[0-9a-fA-F]".repeat(32);
    format!(
        "CASE WHEN replace(({expression}),'-','') NOT GLOB '*{pattern}*' THEN ({expression}) END"
    )
}

impl Operation {
    pub fn new(tool: &str, client: &str) -> Self {
        // Do not copy a caller's request, claim or launch UUID into the audit key.
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            tool: tool.into(),
            client: {
                let name: String = client
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(128)
                    .collect();
                if name.trim().is_empty() {
                    "MCP".into()
                } else {
                    name
                }
            },
        }
    }

    // TEMP triggers belong to this call's connection only. Even a batch using
    // multiple transactions records exactly the rows that actually committed.
    pub(crate) fn attach(&self, db: &Connection) -> Result<()> {
        db.execute_batch(&TRIGGERS)?;
        db.execute(
            &format!(
                "INSERT INTO audit_context VALUES (?1,?2,coalesce({},'MCP'))",
                label("?3")
            ),
            params![self.id, self.tool, self.client],
        )?;
        Ok(())
    }

    // Rejected attempts have no business transaction to attach to. Only retain
    // the requested numeric targets, never arguments or raw error messages.
    pub fn failed(&self, store: &Store, target: Target) -> Result<()> {
        let (resource, ids) = match target {
            Target::Task(id) => ("task", vec![id]),
            Target::Batch(ids) => ("task", ids),
            Target::Defect(id) => ("defect", vec![id]),
            Target::Project(id) => ("project", vec![id]),
            Target::Call => ("call", vec![]),
        };
        let db = store.connect()?;
        let client = label("?2");
        let sql = format!(
            "INSERT INTO mcp_audit(operation,created_at,client,tool,task_id,resource,resource_id,outcome)
             SELECT ?1,{NOW},coalesce({client},'MCP'),?3,
                    CASE ?4 WHEN 'task' THEN value
                            WHEN 'defect' THEN (SELECT task_id FROM defects WHERE id=value) END,
                    ?4,value,'failed'
             FROM (SELECT DISTINCT value FROM json_each(?5)
                   UNION ALL SELECT NULL WHERE json_array_length(?5)=0)"
        );
        db.execute(
            &sql,
            params![
                self.id,
                self.client,
                self.tool,
                resource,
                serde_json::to_string(&ids)?
            ],
        )?;
        Ok(())
    }
}

// Only schema identifiers and fixed SQL expressions appear in these rules.
// Runtime client and tool metadata enter through bound parameters.
static TRIGGERS: LazyLock<String> = LazyLock::new(|| {
    let mut sql =
        String::from("CREATE TEMP TABLE audit_context(operation TEXT, tool TEXT, client TEXT);");
    let mut trigger = |table: &str,
                       action: &str,
                       resource: &str,
                       id: &str,
                       task: &str,
                       agent: &str,
                       fields: &str,
                       condition: &str| {
        let outcome = match action {
            "INSERT" => "created",
            "UPDATE" => "updated",
            "DELETE" => "deleted",
            _ => unreachable!(),
        };
        let agent = if agent == "NULL" {
            String::from("NULL")
        } else {
            label(agent)
        };
        sql.push_str(&format!(
            "CREATE TEMP TRIGGER audit_{table}_{action} AFTER {action} ON main.{table}
             WHEN {condition}
             BEGIN
                INSERT INTO mcp_audit(operation,created_at,client,agent,tool,task_id,resource,resource_id,outcome,fields)
                SELECT operation,{NOW},client,{agent},tool,{task},'{resource}',{id},'{outcome}',{fields}
                FROM audit_context;
             END;"
        ));
    };

    for (table, resource, task, columns) in [
        (
            "tasks",
            "task",
            "NEW.id",
            "title description criteria_json status agent branch pr_url session_url priority planned_date due_date project_id archived_at",
        ),
        (
            "defects",
            "defect",
            "NEW.task_id",
            "title description severity resolution duplicate_of project_id task_id",
        ),
        (
            "prompts",
            "prompt",
            "NULL",
            "name category project_id tags_json body favorite archived",
        ),
        (
            "projects",
            "project",
            "NULL",
            "name notes repository default_branch target_environments environment_branches",
        ),
        (
            "task_events",
            "verification",
            "NEW.task_id",
            "delivery_reviews_json delivery_environments_json delivery_reports_json environment_observations_json",
        ),
    ] {
        if table != "task_events" {
            let reporter = if table == "defects" {
                "NEW.reporting_agent"
            } else {
                "NULL"
            };
            trigger(
                table, "INSERT", resource, "NEW.id", task, reporter, "''", "1",
            );
            if table != "defects" {
                let deleted = if table == "tasks" { "OLD.id" } else { "NULL" };
                trigger(
                    table, "DELETE", resource, "OLD.id", deleted, "NULL", "''", "1",
                );
            }
        }
        let mut changed = Vec::new();
        let mut names = Vec::new();
        for column in columns.split_whitespace() {
            let test = format!("NEW.{column} IS NOT OLD.{column}");
            let label = column.trim_end_matches("_json");
            names.push(format!("CASE WHEN {test} THEN '{label},' ELSE '' END"));
            changed.push(test);
        }
        let actor = match table {
            "task_events" => "NEW.actor",
            "tasks" => "CASE WHEN tool='claim_task' THEN NEW.agent END",
            _ => "NULL",
        };
        trigger(
            table,
            "UPDATE",
            resource,
            "NEW.id",
            task,
            actor,
            &format!("rtrim({},',')", names.join("||")),
            &changed.join(" OR "),
        );
    }
    trigger(
        "task_events",
        "INSERT",
        "event",
        "NEW.id",
        "NEW.task_id",
        "CASE WHEN NEW.kind!='returned' THEN NEW.actor END",
        "NEW.kind",
        "NEW.kind IN ('progress','agent_verification','returned')",
    );
    trigger(
        "watch_snapshots",
        "INSERT",
        "watch_item",
        "NEW.watch_id",
        "NULL",
        "NEW.agent",
        "'snapshot'",
        "1",
    );
    trigger(
        "watch_snapshots",
        "UPDATE",
        "watch_item",
        "NEW.watch_id",
        "NULL",
        "NEW.checked_by",
        "'checked_at'",
        "NEW.checked_at IS NOT OLD.checked_at",
    );
    for (action, row) in [("INSERT", "NEW"), ("DELETE", "OLD")] {
        trigger(
            "watch_links",
            action,
            "watch_link",
            &format!("{row}.id"),
            &format!("{row}.task_id"),
            "NULL",
            &format!("CASE WHEN {row}.task_id IS NULL THEN 'defect_id' ELSE 'task_id' END"),
            "1",
        );
    }
    let task_agent = "(SELECT agent FROM tasks WHERE id=NEW.task_id)";
    for (table, resource, id, task, agent) in [
        (
            "task_comments",
            "comment",
            "NEW.id",
            "NEW.task_id",
            "NEW.agent",
        ),
        (
            "task_batch_proposals",
            "task_batch",
            "NEW.id",
            "NULL",
            "NEW.agent",
        ),
        (
            "subtask_proposals",
            "proposal",
            "NEW.id",
            "NEW.parent_id",
            "NEW.agent",
        ),
        (
            "task_git_links",
            "git_link",
            "NEW.id",
            "NEW.task_id",
            task_agent,
        ),
        (
            "attachments",
            "attachment",
            "NEW.id",
            "coalesce(NEW.task_id,(SELECT task_id FROM defects WHERE id=NEW.defect_id))",
            "NULL",
        ),
        (
            "task_dependencies",
            "prerequisite",
            "NEW.blocker_id",
            "NEW.task_id",
            "NULL",
        ),
    ] {
        trigger(table, "INSERT", resource, id, task, agent, "''", "1");
    }
    trigger(
        "task_git_links",
        "UPDATE",
        "git_link",
        "NEW.id",
        "NEW.task_id",
        task_agent,
        "'commits'",
        "NEW.commits_json IS NOT OLD.commits_json",
    );
    trigger(
        "edit_history",
        "INSERT",
        "edit",
        "NEW.id",
        "NEW.task_id",
        "NULL",
        "'tags'",
        "EXISTS(SELECT 1 FROM json_each(NEW.changes_json) WHERE value->>'field'='tags')",
    );
    sql
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_audit_insert_rolls_back_the_claim_without_affecting_other_connections() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("audit.sqlite3")).unwrap();
        let task = store.create("Task", "", vec!["Check".into()]).unwrap();
        let op = Arc::new(Operation::new("claim_task", "Client A"));
        let agent = store.for_mcp_write(&op);
        let db = store.connect().unwrap();
        db.execute_batch(
            "CREATE TRIGGER deny_audit BEFORE INSERT ON mcp_audit
             BEGIN SELECT raise(ABORT, 'audit unavailable'); END;",
        )
        .unwrap();
        let claim = uuid::Uuid::new_v4().to_string();
        let error = agent.claim(task.id, "Tester", &claim).unwrap_err();
        assert!(error.to_string().contains("audit unavailable"));
        assert_eq!(
            store.detail(task.id, None).unwrap().task.status,
            crate::Status::Ready
        );
        assert!(store.list_mcp_audit(None, None).unwrap().items.is_empty());
        db.execute_batch("DROP TRIGGER deny_audit").unwrap();
        agent.claim(task.id, "Tester", &claim).unwrap();
        store
            .create("Outside MCP", "", vec!["Check".into()])
            .unwrap();
        let entries = store.list_mcp_audit(None, None).unwrap().items;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].client, "Client A");
    }
}
