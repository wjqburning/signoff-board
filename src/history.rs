use crate::{
    Attachment, Defect, Editor, NOW, Page, Result, Status, Store, Task, active_claim_event_id,
    column_error,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum EditTarget {
    Task(i64),
    Defect(i64),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edit {
    pub id: i64,
    pub actor: String,
    pub created_at: String,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Change {
    pub field: Field,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Description,
    Criteria,
    Priority,
    Tags,
    DueDate,
    PlannedDate,
    Project,
    Branch,
    PrUrl,
    SessionUrl,
    Severity,
    DuplicateOf,
    Status,
    Attachments,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequirementsChange {
    pub id: i64,
    pub created_at: String,
    pub fields: Vec<Field>,
    pub message: String,
}

fn requirements(field: Field) -> bool {
    matches!(field, Field::Title | Field::Description | Field::Criteria)
}

impl Edit {
    pub(crate) fn requirement_fields(&self) -> Vec<Field> {
        self.changes
            .iter()
            .map(|c| c.field)
            .filter(|f| requirements(*f))
            .collect()
    }
}

pub(crate) fn read_edit(row: &rusqlite::Row<'_>) -> rusqlite::Result<Edit> {
    let changes =
        serde_json::from_str(&row.get::<_, String>(3)?).map_err(|e| column_error(3, e))?;
    Ok(Edit {
        id: row.get(0)?,
        actor: row.get(1)?,
        created_at: row.get(2)?,
        changes,
    })
}

pub(crate) fn latest_change(
    db: &Connection,
    claim: Option<i64>,
) -> Result<Option<RequirementsChange>> {
    let Some(claim) = claim else { return Ok(None) };
    let edit = db
        .query_row(
            "SELECT id, actor, created_at, changes_json FROM edit_history
         WHERE claim_event_id = ?1 ORDER BY id DESC LIMIT 1",
            [claim],
            read_edit,
        )
        .optional()?;
    Ok(edit.map(|edit| RequirementsChange {
        id: edit.id,
        fields: edit.requirement_fields(),
        created_at: edit.created_at,
        message: "Requirements changed during this claim. Re-read the current task and check every criterion. Pass this id as requirements_change_id when recording verification.".into(),
    }))
}

impl Store {
    pub fn edit_history(&self, target: EditTarget, before_id: Option<i64>) -> Result<Page<Edit>> {
        const LIMIT: usize = 10;
        let (column, id) = match target {
            EditTarget::Task(id) => ("task_id", id),
            EditTarget::Defect(id) => ("defect_id", id),
        };
        let db = self.connect()?;
        let mut stmt = db.prepare(&format!(
            "SELECT id, actor, created_at, changes_json FROM edit_history
             WHERE {column} = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3"
        ))?;
        let items = stmt
            .query_map(
                params![id, before_id.unwrap_or(i64::MAX), (LIMIT + 1) as i64],
                read_edit,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Page::from_rows(items, LIMIT, |edit| edit.id))
    }
}

fn enum_value(value: impl Serialize) -> Result<String> {
    Ok(serde_json::from_value(serde_json::to_value(value)?)?)
}

#[derive(Default, PartialEq)]
pub(crate) struct Changes(pub(crate) Vec<Change>);

impl Changes {
    pub(crate) fn requirements_changed(&self) -> bool {
        self.0.iter().any(|c| requirements(c.field))
    }

    pub(crate) fn priority(&mut self, old: crate::Priority, new: crate::Priority) -> Result<()> {
        self.add(Field::Priority, &enum_value(old)?, &enum_value(new)?);
        Ok(())
    }

    pub(crate) fn project(&mut self, old: Option<(i64, &str)>, new: Option<(i64, &str)>) {
        let label = |(id, name): (i64, &str)| format!("#{id} {name}");
        self.optional(Field::Project, &old.map(label), &new.map(label));
    }

    fn add(&mut self, field: Field, before: &str, after: &str) {
        if before != after {
            self.0.push(Change {
                field,
                before: before.into(),
                after: after.into(),
            });
        }
    }

    fn optional(&mut self, field: Field, before: &Option<String>, after: &Option<String>) {
        self.add(
            field,
            before.as_deref().unwrap_or_default(),
            after.as_deref().unwrap_or_default(),
        );
    }

    fn files(&mut self, before: &[Attachment], after: &[Attachment]) {
        let names = |files: &[Attachment]| {
            files
                .iter()
                .map(|f| format!("#{} {}", f.id, f.name))
                .collect::<Vec<_>>()
                .join("\n")
        };
        self.add(Field::Attachments, &names(before), &names(after));
    }

    pub(crate) fn save(
        self,
        db: &Connection,
        target: EditTarget,
        claim: Option<i64>,
        editor: Editor,
    ) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let (task, defect) = match target {
            EditTarget::Task(id) => (Some(id), None),
            EditTarget::Defect(id) => (None, Some(id)),
        };
        let changes = serde_json::to_string(&self.0)?;
        db.execute(
            &format!(
                "INSERT INTO edit_history(task_id,defect_id,claim_event_id,actor,created_at,changes_json)
                 VALUES(?1,?2,?3,?5,{NOW},?4)"
            ),
            params![task, defect, claim, changes,editor.name()],
        )?;
        Ok(())
    }
}

pub(crate) fn task_changes(old: &Task, new: &Task) -> Result<Changes> {
    let mut edits = Changes::default();
    edits.add(Field::Title, &old.title, &new.title);
    edits.add(Field::Description, &old.description, &new.description);
    let lines = |task: &Task| {
        task.criteria
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {}", i + 1, s.replace('\n', "\n   ")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    edits.add(Field::Criteria, &lines(old), &lines(new));
    edits.priority(old.priority, new.priority)?;
    edits.add(Field::Tags, &old.tags.join(", "), &new.tags.join(", "));
    edits.optional(Field::DueDate, &old.due_date, &new.due_date);
    edits.optional(Field::PlannedDate, &old.planned_date, &new.planned_date);
    edits.project(
        old.project.as_ref().map(|p| (p.id, p.name.as_str())),
        new.project.as_ref().map(|p| (p.id, p.name.as_str())),
    );
    edits.optional(Field::Branch, &old.context.branch, &new.context.branch);
    edits.optional(Field::PrUrl, &old.context.pr_url, &new.context.pr_url);
    edits.optional(
        Field::SessionUrl,
        &old.context.session_url,
        &new.context.session_url,
    );
    Ok(edits)
}

impl Changes {
    pub(crate) fn save_task(
        mut self,
        db: &Connection,
        new: &Task,
        old_files: Option<&[Attachment]>,
        editor: Editor,
    ) -> Result<()> {
        if let Some(files) = old_files {
            self.files(files, &crate::attachments::list(db, Some(new.id), None)?);
        }
        let claim = if new.status == Status::InProgress
            && new.agent.is_some()
            && self.requirements_changed()
        {
            active_claim_event_id(db, new.id)?
        } else {
            None
        };
        self.save(db, EditTarget::Task(new.id), claim, editor)
    }
}

pub(crate) fn defect_edit(
    db: &Connection,
    old: &Defect,
    new: &Defect,
    editor: Editor,
) -> Result<()> {
    let mut edits = Changes::default();
    edits.add(Field::Title, &old.summary.title, &new.summary.title);
    edits.add(Field::Description, &old.description, &new.description);
    edits.add(
        Field::Status,
        &enum_value(old.summary.status)?,
        &enum_value(new.summary.status)?,
    );
    let original = |d: &Defect| d.summary.duplicate_of.map(|id| format!("#{id}"));
    edits.optional(Field::DuplicateOf, &original(old), &original(new));
    let severity = |d: &Defect| d.summary.severity.map(enum_value).transpose();
    edits.optional(Field::Severity, &severity(old)?, &severity(new)?);
    let project = |d: &Defect| d.summary.project_id.map(|id| format!("#{id}"));
    edits.optional(Field::Project, &project(old), &project(new));
    edits.files(&old.attachments, &new.attachments);
    edits.save(db, EditTarget::Defect(new.summary.id), None, editor)
}
