use super::{
    DefectStatus, EditTarget, Editor, Entry, Error, Project, Result, Status, Store, Task,
    TaskDraft, TaskReference, defects, history, identifier, project_by_id, replayed_event,
    required, task_by_id,
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PrepareTask {
    /// An existing Planning task or a Needs review defect to convert and prepare together.
    pub target: EditTarget,
    /// Current edit_revision of the target.
    pub expected_revision: i64,
    /// Fresh UUID v4 for this proposal. Reuse only for an identical retry.
    pub request_id: String,
    /// Short Markdown plan describing scope and verification. No credentials.
    pub plan: String,
    /// Only new criteria. Existing requirements are retained in their original order.
    #[serde(default)]
    pub add_criteria: Vec<String>,
    /// Only new prerequisite task IDs. Existing prerequisites are preserved.
    #[serde(default)]
    pub add_prerequisites: Vec<i64>,
}

#[derive(PartialEq)]
struct Preview {
    project: Option<Project>,
    title: String,
    description: String,
    criteria: Vec<String>,
    existing: Vec<TaskReference>,
    additions: Vec<TaskReference>,
}

impl PrepareTask {
    fn preview(&self, db: &Connection) -> Result<Preview> {
        let mut existing = Vec::new();
        let (id, project, mut draft) = match self.target {
            EditTarget::Task(id) => {
                let task = task_by_id(db, id)?;
                if task.status != Status::Planned
                    || task.archived_at.is_some()
                    || task.edit_revision != self.expected_revision
                {
                    return Err(Error::Conflict(
                        "Read the current Planning task before preparing it.",
                    ));
                }
                existing = super::task_relations(db, id)?.prerequisites;
                (
                    Some(id),
                    task.project,
                    TaskDraft {
                        title: task.title,
                        description: task.description,
                        criteria: task.criteria,
                    },
                )
            }
            EditTarget::Defect(id) => {
                let defect = defects::defect_record(db, id)?;
                if defect.summary.status != DefectStatus::NeedsReview
                    || defect.edit_revision != self.expected_revision
                {
                    return Err(Error::Conflict(
                        "Read the current pending defect or prepare its linked task.",
                    ));
                }
                let project = defect
                    .summary
                    .project_id
                    .map(|pid| project_by_id(db, pid))
                    .transpose()?;
                (
                    None,
                    project,
                    TaskDraft {
                        title: defect.summary.title,
                        description: defect.description,
                        criteria: Vec::new(),
                    },
                )
            }
        };
        draft.criteria.extend_from_slice(&self.add_criteria);
        let draft = draft.validated(true)?;
        let kept = draft.criteria.len() - self.add_criteria.len();
        for i in kept..draft.criteria.len() {
            if draft.criteria[..i].contains(&draft.criteria[i]) {
                return Err(Error::Conflict("Add only new acceptance criteria."));
            }
        }
        let additions = Store::check_prerequisites(db, id, &self.add_prerequisites)?;
        if additions.len() != self.add_prerequisites.len()
            || additions
                .iter()
                .any(|a| existing.iter().any(|e| e.id == a.id))
        {
            return Err(Error::Conflict("Add only new, distinct prerequisites."));
        }
        Ok(Preview {
            project,
            title: draft.title,
            description: draft.description,
            criteria: draft.criteria,
            existing,
            additions,
        })
    }

    fn message(&self, preview: &Preview) -> String {
        let mut message = match self.target {
            EditTarget::Task(id) => {
                format!("Prepare task #{id} for an agent? / 确认将任务 #{id} 设为待领取？")
            }
            EditTarget::Defect(id) => format!(
                "Convert defect #{id} and make the repair Ready? / 确认将缺陷 #{id} 转为任务并交给 Agent？"
            ),
        };
        if let Some(project) = &preview.project {
            message.push_str(&format!(
                "\nProject / 项目 #{} {:?}",
                project.id, project.name
            ));
        }
        message.push_str(&format!(
            "\n{:?}\n{}\n\nPlan / 执行计划\n{}\n\nCriteria / 验收条件",
            preview.title, preview.description, self.plan
        ));
        let kept = preview.criteria.len() - self.add_criteria.len();
        for (i, criterion) in preview.criteria.iter().enumerate() {
            if i == kept {
                message.push_str("\nAdded / 新增");
            }
            message.push_str(&format!("\n{}. {}", i + 1, criterion));
        }
        for (label, tasks) in [
            ("Prerequisites / 已有前置任务", &preview.existing),
            ("Add prerequisites / 新增前置任务", &preview.additions),
        ] {
            if !tasks.is_empty() {
                message.push_str(&format!("\n\n{label}"));
                for task in tasks {
                    message.push_str(&format!(
                        "\n#{} {:?} ({})",
                        task.id,
                        task.title,
                        task.status.key()
                    ));
                }
            }
        }
        message.push_str("\n\nThe agent must claim separately after all prerequisites finish. No release or sign-off.\n前置任务全部完成后 Agent 才能另行领取。本次不授权发布或通过验收。");
        message
    }
}

impl Store {
    /// The host must obtain a human decision outside the transaction. The model supplies only the proposal.
    pub async fn prepare_task<F>(
        &self,
        mut proposal: PrepareTask,
        confirm: impl FnOnce(String) -> F,
    ) -> Result<Task>
    where
        F: Future<Output = Result<()>>,
    {
        proposal.request_id = identifier(&proposal.request_id)?;
        proposal.plan = required(proposal.plan.trim(), "Execution plan", 8000)?;
        if proposal.add_prerequisites.len() > 30
            || proposal.add_criteria.len() > crate::MAX_CRITERIA
        {
            return Err(Error::Conflict(
                "Use at most 30 prerequisites and 20 acceptance criteria.",
            ));
        }
        let fingerprint =
            serde_json::to_string(&Sha256::digest(serde_json::to_vec(&proposal)?)[..])?;
        let entry = Entry {
            kind: "marked_ready",
            actor: "Human",
            note: &proposal.plan,
            data: Some(&fingerprint),
            request_id: Some(&proposal.request_id),
            claim_id: None,
        };
        let preview = {
            let mut db = self.connect()?;
            let tx = db.transaction()?;
            if let Some((id, _)) = replayed_event(&tx, None, &entry)? {
                return task_by_id(&tx, id);
            }
            proposal.preview(&tx)?
        };
        confirm(proposal.message(&preview)).await?;

        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((id, _)) = replayed_event(&tx, None, &entry)? {
            return task_by_id(&tx, id);
        }
        // Dependency changes do not increment the target's edit_revision.
        if proposal.preview(&tx)? != preview {
            return Err(Error::Conflict(
                "The plan changed. Read it again and request confirmation.",
            ));
        }
        let id = match proposal.target {
            EditTarget::Task(id) => id,
            EditTarget::Defect(id) => Self::convert_defect_in(&tx, id, proposal.expected_revision)?,
        };
        let before = task_by_id(&tx, id)?;
        Self::add_prerequisites(&tx, id, &proposal.add_prerequisites)?;
        if !proposal.add_criteria.is_empty() {
            tx.execute(
                "UPDATE tasks SET criteria_json=?2 WHERE id=?1",
                params![id, serde_json::to_string(&preview.criteria)?],
            )?;
        }
        Self::record_transition(&tx, &before, Status::Ready, entry)?;
        let task = task_by_id(&tx, id)?;
        history::task_changes(&before, &task)?.save_task(&tx, &task, None, Editor::Agent)?;
        tx.commit()?;
        Ok(task)
    }
}
