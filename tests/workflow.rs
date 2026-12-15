use std::{
    collections::HashMap,
    sync::{Arc, Barrier},
};

use signoff_board::{
    BoardScope, CardChanges, CriterionResult, DashboardPages, Decision, DefectAction, DefectDraft,
    DefectQuery, DefectStatus, DependencyAction, DuePeriod, EditTarget, Error, InitialStatus,
    Priority, ProjectDraft, ProjectFilters, SearchHit, Severity, SourceKind, Status, Store,
    TaskAction, TaskContext, TaskDraft, TaskEditOptions, TaskFilters, TaskPlacement, TaskSchedule,
    Verification,
};
use uuid::Uuid;

fn defects_in(status: DefectStatus) -> DefectQuery {
    DefectQuery {
        status: Some(status),
        ..Default::default()
    }
}

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn verify(first: bool, second: bool) -> Verification {
    Verification {
        responses: vec![],
        defect_retest: None,
        deliveries: vec![],
        files: vec![],
        commits: vec![],
        tests: vec![],
        summary: "Checked the acceptance criteria.".into(),
        checks: vec![
            CriterionResult::Individual {
                criterion: 1,
                passed: first,
                evidence: "Ran the tests.".into(),
            },
            CriterionResult::Individual {
                criterion: 2,
                passed: second,
                evidence: "Inspected the saved output.".into(),
            },
        ],
        references: vec!["branch:fix-preview".into()],
    }
}

fn archive_current(store: &Store, id: i64) -> signoff_board::Result<signoff_board::Task> {
    let revision = store.detail(id, None)?.task.edit_revision;
    store.archive_task(id, revision)
}
#[path = "workflow/archive.rs"]
mod archive;
#[path = "workflow/dashboard.rs"]
mod dashboard;
#[path = "workflow/defects.rs"]
mod defects;
#[path = "workflow/edits.rs"]
mod edits;
#[path = "workflow/graph.rs"]
mod graph;
#[path = "workflow/lifecycle.rs"]
mod lifecycle;
#[path = "workflow/migrations.rs"]
mod migrations;
#[path = "workflow/planning.rs"]
mod planning;
#[path = "workflow/projects.rs"]
mod projects;
#[path = "workflow/reviews.rs"]
mod reviews;
#[path = "workflow/schedule.rs"]
mod schedule;
