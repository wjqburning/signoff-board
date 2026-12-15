use crate::{Project, ProjectDraft};
#[cfg(feature = "mcp")]
use crate::{ProjectPatch, Result};

impl From<&Project> for ProjectDraft {
    fn from(project: &Project) -> Self {
        Self {
            name: project.name.clone(),
            repository: project.repository.clone(),
            default_branch: project.default_branch.clone(),
            target_environments: project.target_environments.clone(),
            environment_branches: project.environment_branches.clone(),
            notes: project.notes.clone(),
        }
    }
}

#[cfg(feature = "mcp")]
impl ProjectPatch {
    pub(super) fn apply(self, project: &Project) -> Result<ProjectDraft> {
        let previous = ProjectDraft::from(project);
        let targets = self
            .target_environments
            .unwrap_or(previous.target_environments);
        let branches = self.environment_branches.unwrap_or_else(|| {
            let mut branches = previous.environment_branches;
            branches.retain(|name, _| targets.iter().any(|env| env.trim() == name));
            branches
        });
        ProjectDraft {
            name: self.name.unwrap_or(previous.name),
            repository: self.repository.unwrap_or(previous.repository),
            default_branch: self.default_branch.unwrap_or(previous.default_branch),
            target_environments: targets,
            environment_branches: branches,
            notes: self.notes.unwrap_or(previous.notes),
        }
        .validated()
    }
}

#[cfg(feature = "mcp")]
mod agent {
    use super::*;
    use crate::{Error, Store, project_by_id, projects::ensure_unique_project_name};
    use rusqlite::TransactionBehavior;
    use std::fmt::Write;

    // Show only fields that will actually change, after validation and normalization.
    fn preview(current: Option<&Project>, next: &ProjectDraft) -> String {
        let mut message = match current {
            Some(project) => format!(
                "Update project / 更新项目 #{} {:?}\nVersion / 版本 {}\nLinked tasks / 关联任务 {}",
                project.id, project.name, project.updated_at, project.task_count
            ),
            None => "Create project / 新建项目".to_owned(),
        };
        message.push_str("\nChanges project settings only. No task criteria, Git access or execution permissions change.\n仅保存项目配置，不改写任务验收条件，不授予 Git 读取或执行权限。");
        let before = current.map(ProjectDraft::from).unwrap_or_default();
        let mut field = |label: &str, old: &str, new: &str| {
            if old == new {
                return;
            }
            write!(message, "\n\n{label}").unwrap();
            if current.is_some() {
                write!(message, "\n− Before / 原内容\n{}", display(old)).unwrap();
            }
            write!(message, "\n+ After / 修改后\n{}", display(new)).unwrap();
        };
        field("Name / 项目名称", &before.name, &next.name);
        field(
            "Repository / 仓库",
            before.repository.as_deref().unwrap_or_default(),
            next.repository.as_deref().unwrap_or_default(),
        );
        field(
            "Default branch / 默认发布分支",
            before.default_branch.as_deref().unwrap_or_default(),
            next.default_branch.as_deref().unwrap_or_default(),
        );
        field(
            "Environments / 环境分支",
            &environments(&before),
            &environments(next),
        );
        field(
            "Notes and acceptance standards / 项目备注与验收标准",
            &before.notes,
            &next.notes,
        );
        message
    }

    fn display(value: &str) -> String {
        if value.is_empty() {
            return "  (empty / 空)".into();
        }
        // Keep document text visually separate from the server's confirmation labels.
        format!("  {}", value.replace('\n', "\n  "))
    }

    fn environments(draft: &ProjectDraft) -> String {
        draft
            .target_environments
            .iter()
            .map(|name| match draft.environment_branches.get(name) {
                Some(branch) => format!("{name:?} → {branch:?}"),
                None => format!("{name:?} → (unset / 未设置)"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    impl Store {
        pub async fn create_project_as_agent<F>(
            &self,
            draft: ProjectDraft,
            confirm: impl FnOnce(String) -> F,
        ) -> Result<Project>
        where
            F: Future<Output = Result<()>>,
        {
            let draft = draft.validated()?;
            ensure_unique_project_name(&self.connect()?, &draft.name, None)?;
            confirm(preview(None, &draft)).await?;
            self.insert_project(draft)
        }

        pub async fn edit_project_as_agent<F>(
            &self,
            id: i64,
            version: &str,
            changes: ProjectPatch,
            confirm: impl FnOnce(String) -> F,
        ) -> Result<Project>
        where
            F: Future<Output = Result<()>>,
        {
            if changes == ProjectPatch::default() {
                return Err(Error::Conflict("Specify project changes."));
            }
            let (previous, draft) = {
                let mut db = self.connect()?;
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let project = project_by_id(&tx, id)?;
                project.check_version(version)?;
                let draft = changes.apply(&project)?;
                if draft == ProjectDraft::from(&project) {
                    return Ok(project);
                }
                let first_setup = (project.notes.is_empty() && !draft.notes.is_empty())
                    || (project.default_branch.is_none() && draft.default_branch.is_some())
                    || (project.target_environments.is_empty()
                        && !draft.target_environments.is_empty())
                    || (project.environment_branches.is_empty()
                        && !draft.environment_branches.is_empty());
                if project.task_count == 0 && !first_setup && project.repository == draft.repository
                {
                    return Self::write_project(tx, project, draft);
                }
                ensure_unique_project_name(&tx, &draft.name, Some(id))?;
                (project, draft)
            };
            // Do not hold SQLite locks across a client interaction. Task counts can
            // change independently of the project version while a form is open.
            confirm(preview(Some(&previous), &draft)).await?;
            let mut db = self.connect()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if project_by_id(&tx, id)? != previous {
                return Err(Error::Conflict(
                    "The project or linked task count changed. Read the project again.",
                ));
            }
            Self::write_project(tx, previous, draft)
        }
    }
}
