//! Read-only discovery. A result never grants a claim or replaces get_task.
use crate::{
    Error, Priority, Result, Store,
    dashboard::{self, DashboardGroup},
};
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FollowUpQuery {
    /// Omit for all projects, including unassigned tasks.
    pub project_id: Option<i64>,
    /// One-based, 20 tasks per page.
    pub page: Option<u32>,
}

#[derive(Serialize)]
pub struct FollowUp {
    id: i64,
    title: String,
    project_id: Option<i64>,
    project: Option<String>,
    priority: Priority,
    planned_date: Option<String>,
    due_date: Option<String>,
    reason: String,
    previous_agent: Option<String>,
    feedback_preview: Option<String>,
    description_preview: String,
    last_blocker_id: Option<i64>,
    unblock_reason: Option<String>,
    unblocked_at: Option<String>,
}

// Even a non-exclusive launch may already have an Agent on the way.
const AVAILABLE: &str = "t.status='ready' AND t.archived_at IS NULL
    AND (?1 IS NULL OR t.project_id=?1)
    AND NOT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id=t.id)
    AND NOT EXISTS (SELECT 1 FROM pending_agent_launches WHERE task_id=t.id)";

impl Store {
    pub fn list_follow_ups(&self, query: &FollowUpQuery) -> Result<DashboardGroup<FollowUp>> {
        let page = query.page.unwrap_or(1);
        if page == 0 || query.project_id.is_some_and(|id| id <= 0) {
            return Err(Error::Invalid(
                "Page and project ID must be positive.".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let total = tx.query_row(
            &format!("SELECT count(*) FROM tasks t WHERE {AVAILABLE}"),
            [query.project_id],
            |r| r.get(0),
        )?;
        const SIZE: i64 = 20;
        dashboard::group(total, page.into(), SIZE, |offset| {
            let mut statement = tx.prepare(&format!(
                "SELECT t.id,t.title,t.project_id,p.name,t.priority,t.planned_date,t.due_date,
                        coalesce(a.kind, CASE WHEN u.id IS NULL THEN 'ready' ELSE 'unblocked' END),
                        a.agent, substr(a.note,1,500), substr(t.description,1,500),
                        u.blocker_id,u.reason,u.cleared_at
                 FROM tasks t LEFT JOIN projects p ON p.id=t.project_id
                 LEFT JOIN current_agent_activity a ON a.task_id=t.id AND a.state='interrupted'
                 LEFT JOIN task_unblocks u ON u.task_id=t.id
                 WHERE {AVAILABLE}
                 ORDER BY a.event_id IS NULL, u.id IS NULL, t.priority DESC, t.due_date NULLS LAST, t.id
                 LIMIT ?2 OFFSET ?3"
            ))?;
            Ok(statement
                .query_map(params![query.project_id, SIZE, offset], |r| {
                    Ok(FollowUp {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        project_id: r.get(2)?,
                        project: r.get(3)?,
                        priority: Priority::read(r, 4)?,
                        planned_date: r.get(5)?,
                        due_date: r.get(6)?,
                        reason: r.get(7)?,
                        previous_agent: r.get(8)?,
                        feedback_preview: r.get(9)?,
                        description_preview: r.get(10)?,
                        last_blocker_id: r.get(11)?,
                        unblock_reason: r.get(12)?,
                        unblocked_at: r.get(13)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DependencyAction::{Add, Remove},
        ProjectDraft, TaskAction, TaskDraft,
    };
    use uuid::Uuid;

    #[test]
    fn only_the_final_dependency_clears_and_reopening_invalidates_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path().join("deps.sqlite3"))?;
        let create = |name| store.create(name, "", vec!["check".into()]);
        let first = create("first")?;
        let last = create("last")?;
        let next = create("next")?;
        let follow = || -> Result<_> {
            Ok(store
                .list_follow_ups(&Default::default())?
                .items
                .into_iter()
                .find(|t| t.id == next.id))
        };
        for blocker in [&first, &last] {
            store.update_dependency(next.id, blocker.id, Add)?;
        }
        for blocker in [&first, &last] {
            assert!(follow()?.is_none());
            let start = store.advance_task(blocker.id, blocker.edit_revision, TaskAction::Start)?;
            store.advance_task(start.id, start.edit_revision, TaskAction::Complete)?;
        }
        let item = follow()?.unwrap();
        assert_eq!(item.reason, "unblocked");
        assert_eq!(item.last_blocker_id, Some(last.id));
        assert_eq!(item.unblock_reason.as_deref(), Some("completed"));
        let completed = store.detail(first.id, None)?.task;
        store.advance_task(first.id, completed.edit_revision, TaskAction::Reopen)?;
        assert!(follow()?.is_none());
        store.update_dependency(next.id, first.id, Remove)?;
        assert_eq!(
            follow()?.unwrap().unblock_reason.as_deref(),
            Some("removed")
        );
        store.update_dependency(next.id, first.id, Add)?;
        let detail = store.detail(first.id, None)?;
        let canceled = store.advance_task(
            first.id,
            detail.task.edit_revision,
            TaskAction::Cancel {
                reason: "obsolete".into(),
                expected_event_id: detail.events.items.first().map(|e| e.id),
            },
        )?;
        assert!(follow()?.is_none());
        store.delete_archived_task(first.id, canceled.edit_revision)?;
        assert_eq!(follow()?.unwrap().last_blocker_id, Some(first.id));
        store.claim(next.id, "Agent", &Uuid::new_v4().to_string())?;
        assert!(follow()?.is_none());
        store.release_claim(
            next.id,
            store.detail(next.id, None)?.active_claim_event_id.unwrap(),
            "**retry**",
        )?;
        let item = follow()?.unwrap();
        assert_eq!(item.reason, "released");
        assert_eq!(item.previous_agent.as_deref(), Some("Agent"));
        assert_eq!(item.feedback_preview.as_deref(), Some("**retry**"));
        assert_eq!(item.last_blocker_id, None);
        Ok(())
    }

    #[test]
    fn follow_ups_are_scoped_paged_and_skip_handoffs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path().join("queue.sqlite3"))?;
        let project = store.create_project(ProjectDraft {
            name: "demo".into(),
            ..Default::default()
        })?;
        let task = store.create_task(
            TaskDraft {
                title: "new".into(),
                description: "界".repeat(501),
                criteria: vec!["check".into()],
            },
            Some(project.id),
            Default::default(),
            None,
            Default::default(),
            Default::default(),
        )?;
        for _ in 0..20 {
            store.create("unassigned", "", vec!["check".into()])?;
        }
        let page = store.list_follow_ups(&FollowUpQuery {
            page: Some(2),
            ..Default::default()
        })?;
        assert_eq!((page.total, page.pages, page.items.len()), (21, 2, 1));
        assert!(
            store
                .list_follow_ups(&FollowUpQuery {
                    page: Some(0),
                    ..Default::default()
                })
                .is_err()
        );
        let scoped = || {
            store.list_follow_ups(&FollowUpQuery {
                project_id: Some(project.id),
                page: None,
            })
        };
        let page = scoped()?;
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].description_preview.chars().count(), 500);
        assert_eq!(page.items[0].reason, "ready");
        #[cfg(any(feature = "desktop", feature = "mcp"))]
        {
            crate::agents::start_agent_task(
                &store,
                task.id,
                task.edit_revision,
                crate::board_ui::BoardLocale::English,
                crate::agents::LaunchMode::Copy(crate::agents::Client::Codex),
            )?;
            assert_eq!(scoped()?.total, 0);
        }
        assert_eq!(
            store.detail(task.id, None)?.task.status,
            crate::Status::Ready
        );
        Ok(())
    }
}
