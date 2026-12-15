use super::*;

#[test]
fn project_overview_and_filtered_pages_keep_totals_and_projects_separate() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("projects.sqlite3")).unwrap();
    let project = |name: &str, repository| {
        store
            .create_project(ProjectDraft {
                name: name.into(),
                repository,
                ..ProjectDraft::default()
            })
            .unwrap()
            .id
    };
    let alpha = project("Alpha", Some(directory.path().to_str().unwrap().into()));
    let beta = project("Beta", Some("https://example.com/beta".into()));
    let empty = project("Empty", None);
    let task = |project_id, priority, due: Option<&str>| {
        store
            .create_task(
                TaskDraft {
                    title: "Login".into(),
                    description: String::new(),
                    criteria: vec![],
                },
                Some(project_id),
                TaskContext::default(),
                None,
                TaskPlacement {
                    status: InitialStatus::Planned,
                    priority,
                    due_date: due.map(str::to_owned),
                    ..TaskPlacement::default()
                },
                Default::default(),
            )
            .unwrap()
    };
    let report = |project_id| {
        store
            .create_defect(
                DefectDraft {
                    title: "Session expired".into(),
                    description: String::new(),
                    project_id: Some(project_id),
                    severity: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let first = task(alpha, Priority::High, Some("2000-01-01"));
    let original = report(alpha);
    for _ in 0..12 {
        task(alpha, Priority::High, None);
        report(alpha);
    }
    task(beta, Priority::High, Some("2000-01-01"));
    report(beta);
    task(alpha, Priority::Low, Some("9999-12-31"));
    let done = task(alpha, Priority::High, Some("2000-01-01"));
    let started = store
        .advance_task(done.id, done.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(done.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    archive_current(&store, done.id).unwrap();
    let ignored = report(alpha);
    store
        .act_on_defect(
            ignored.summary.id,
            ignored.edit_revision,
            DefectAction::Ignore,
        )
        .unwrap();

    let board = store
        .board_snapshot(
            None,
            &TaskFilters {
                project_id: Some(beta),
                ..TaskFilters::default()
            },
            &HashMap::new(),
            BoardScope::Board,
        )
        .unwrap();
    let projects = store.list_projects().unwrap();
    assert!(
        projects
            .iter()
            .eq(board.projects.iter().map(|item| &item.project))
    );
    assert_eq!(
        store.detail(first.id, None).unwrap().task.project.as_ref(),
        projects.first()
    );
    let counts = |id| {
        let item = board
            .projects
            .iter()
            .find(|item| item.project.id == id)
            .unwrap();
        assert_eq!(
            item.repository_shortcuts,
            id == alpha && cfg!(target_os = "macos")
        );
        (
            item.project.task_count,
            item.unfinished_count,
            item.overdue_count,
            item.pending_defect_count,
        )
    };
    assert_eq!(counts(alpha), (15, 14, 1, 13));
    assert_eq!(counts(beta), (1, 1, 1, 1));
    assert_eq!(counts(empty), (0, 0, 0, 0));

    let filters = ProjectFilters {
        tag: None,
        task_query: Some(" LOGin ".into()),
        task_status: Some(Status::Planned),
        priority: Some(Priority::High),
        defect_query: Some("Expir".into()),
        defect_status: Some(DefectStatus::NeedsReview),
    };
    let page = store.project_snapshot(alpha, None, None, &filters).unwrap();
    assert_eq!((page.task_count, page.defect_count), (13, 13));
    assert_eq!((page.tasks.items.len(), page.defects.items.len()), (12, 12));
    let next = store
        .project_snapshot(
            alpha,
            page.tasks.next_before_id,
            page.defects.next_before_id,
            &filters,
        )
        .unwrap();
    assert_eq!((next.task_count, next.defect_count), (13, 13));
    assert_eq!((next.tasks.items.len(), next.defects.items.len()), (1, 1));
    assert_eq!(next.tasks.items[0].id, first.id);
    assert_eq!(next.defects.items[0].id, original.summary.id);
    assert_eq!(
        (next.tasks.next_before_id, next.defects.next_before_id),
        (None, None)
    );

    let specific = ProjectFilters {
        task_query: Some(format!("#{}", done.id)),
        task_status: Some(Status::Done),
        defect_query: Some(format!("#{}", ignored.summary.id)),
        defect_status: Some(DefectStatus::Ignored),
        ..ProjectFilters::default()
    };
    let result = store
        .project_snapshot(alpha, None, None, &specific)
        .unwrap();
    assert_eq!((result.task_count, result.defect_count), (1, 1));
    assert_eq!(result.tasks.items[0].id, done.id);
    assert!(result.tasks.items[0].archived_at.is_some());
    assert_eq!(result.defects.items[0].id, ignored.summary.id);
    let other = store.project_snapshot(beta, None, None, &specific).unwrap();
    assert_eq!((other.task_count, other.defect_count), (0, 0));
    assert!(other.tasks.items.is_empty() && other.defects.items.is_empty());
}

#[test]
fn project_title_and_agent_filters_apply_before_pagination() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("board.sqlite3")).unwrap();
    let boards = store
        .create_project(ProjectDraft {
            name: "Boards".into(),
            ..ProjectDraft::default()
        })
        .unwrap();
    let mut matches = Vec::new();
    for number in 0..55 {
        let task = store
            .create_task(
                TaskDraft {
                    title: format!("Preview {number}"),
                    description: String::new(),
                    criteria: vec!["It works".into()],
                },
                Some(boards.id),
                TaskContext::default(),
                None,
                Default::default(),
                Default::default(),
            )
            .unwrap();
        store.claim(task.id, "Codex", &id()).unwrap();
        matches.push(task.id);
    }
    let unrelated = store
        .create("Preview elsewhere", "", vec!["It works".into()])
        .unwrap();
    store.claim(unrelated.id, "Codex", &id()).unwrap();
    let other_agent = store
        .create_task(
            TaskDraft {
                title: "Preview with another agent".into(),
                description: String::new(),
                criteria: vec!["It works".into()],
            },
            Some(boards.id),
            TaskContext::default(),
            None,
            Default::default(),
            Default::default(),
        )
        .unwrap();
    store.claim(other_agent.id, "Other", &id()).unwrap();
    matches.reverse();
    let filters = TaskFilters {
        tag: None,
        query: Some("preview".into()),
        project_id: Some(boards.id),
        agent: Some("Codex".into()),
    };
    let board = store
        .board_snapshot(
            Some(Status::InProgress),
            &filters,
            &HashMap::new(),
            BoardScope::Board,
        )
        .unwrap();
    assert_eq!(board.lanes.len(), 1);
    assert_eq!(board.projects.len(), 1);
    assert_eq!(board.projects[0].project.name, "Boards");
    assert_eq!(board.projects[0].project.task_count, 56);
    assert_eq!(board.agents, ["Codex", "Other"]);
    let first = &board.lanes[0].page;
    assert_eq!(
        first.items.iter().map(|item| item.id).collect::<Vec<_>>(),
        matches[..50]
    );
    let next = store
        .list_board_tasks(Status::InProgress, first.next_before_id, &filters, true)
        .unwrap();
    assert_eq!(
        next.items.iter().map(|item| item.id).collect::<Vec<_>>(),
        matches[50..]
    );
    assert!(next.next_before_id.is_none());
}

#[test]
fn project_flags_duplicate_hints_and_reopening_preserve_the_link() {
    use signoff_board::PlanningAction::*;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("project.sqlite3")).unwrap();
    let project = |name: &str| {
        store
            .create_project(ProjectDraft {
                name: name.into(),
                ..Default::default()
            })
            .unwrap()
            .id
    };
    let other = project("A");
    let project_id = project("Z");
    let report = |pid, title: &str| {
        store
            .report_defect(
                DefectDraft {
                    severity: None,
                    title: title.into(),
                    description: "repro".into(),
                    project_id: Some(pid),
                },
                "Codex",
                &id(),
            )
            .unwrap()
    };
    report(other, "App crash");
    let original = report(project_id, "App crash");
    assert!(original.possible_duplicates.is_empty());
    let similar = report(project_id, "APP crash on save");
    assert_eq!(
        similar.possible_duplicates[0].summary.id,
        original.summary.id
    );
    assert_eq!(similar.summary.status, DefectStatus::NeedsReview);
    let did = original.summary.id;
    let task = store.convert_defect(did, original.edit_revision).unwrap();
    let task = store
        .advance_task(task.id, task.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(task.id, task.edit_revision, TaskAction::Complete)
        .unwrap();
    let defect = store.get_defect(did).unwrap();
    let closed = store
        .act_on_defect(did, defect.edit_revision, DefectAction::Verify)
        .unwrap();
    store
        .plan(Favorite {
            project_id,
            value: true,
        })
        .unwrap();
    let projects = || {
        store
            .dashboard_snapshot("2096-01-01", &Default::default())
            .unwrap()
            .projects
    };
    assert_eq!(projects()[0].project.id, project_id);
    assert_eq!(projects()[0].completed_count, 1);
    store
        .plan(ArchiveProject {
            project_id,
            value: true,
        })
        .unwrap();
    assert!(projects()[1].archived);
    archive_current(&store, task.id).unwrap();
    let reopen = |reason: &str| {
        store.act_on_defect(
            did,
            closed.edit_revision,
            DefectAction::Reopen {
                reason: reason.into(),
            },
        )
    };
    assert!(reopen("  ").is_err());
    let reopened = reopen("back again").unwrap();
    assert_eq!(reopened.summary.status, DefectStatus::Converted);
    assert_eq!(reopened.summary.task_id, Some(task.id));
    assert!(reopen("stale").is_err());
    assert_eq!(
        store
            .detail(task.id, None)
            .unwrap()
            .latest_return
            .unwrap()
            .note,
        "back again"
    );
    assert_eq!(
        store
            .edit_history(EditTarget::Defect(did), None)
            .unwrap()
            .items[0]
            .changes[0]
            .before,
        "closed"
    );
    store
        .plan(ArchiveProject {
            project_id,
            value: false,
        })
        .unwrap();
    assert_eq!(projects()[0].completed_count, 0);
}
