use super::*;

#[test]
fn dashboard_counts_every_match_and_pages_each_group_independently() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("dashboard.sqlite3")).unwrap();
    let today = "2028-02-29";
    let first = || {
        store
            .dashboard_snapshot(today, &DashboardPages::default())
            .unwrap()
    };
    assert_eq!(first().planned.total, 0);
    assert!(matches!(
        store.dashboard_snapshot("2028-02-30", &DashboardPages::default()),
        Err(Error::Invalid(_))
    ));
    let mut tasks = Vec::new();
    for index in 0..5 {
        tasks.push(
            store
                .create_task(
                    TaskDraft {
                        title: format!("Task {index}"),
                        description: String::new(),
                        criteria: vec![],
                    },
                    None,
                    TaskContext::default(),
                    None,
                    TaskPlacement {
                        status: InitialStatus::Planned,
                        planned_date: Some(today.into()),
                        due_date: Some("2028-02-28".into()),
                        ..Default::default()
                    },
                    Default::default(),
                )
                .unwrap(),
        );
    }
    let new_defect = |index| {
        store
            .create_defect(
                DefectDraft {
                    title: format!("Defect {index}"),
                    description: String::new(),
                    project_id: None,
                    severity: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let oldest = new_defect(0);
    assert_eq!(first().defects.total, 1);
    for index in 1..5 {
        new_defect(index);
    }
    let snapshot = first();
    assert_eq!(snapshot.planned.total, 5);
    assert_eq!(snapshot.planned.items.len(), 4);
    assert_eq!(snapshot.overdue.total, 5);
    assert_eq!(snapshot.defects.total, 5);
    let filters = TaskFilters {
        query: Some("No matching task".into()),
        ..Default::default()
    };
    assert_eq!(
        store
            .board_snapshot(None, &filters, &HashMap::new(), BoardScope::Board)
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(
        store
            .today_snapshot(today, &filters, &HashMap::default())
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(
        store
            .week_snapshot(today, &filters, &HashMap::default())
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(
        store
            .calendar_snapshot(today, &filters, 1)
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(snapshot.defects.items[0].title, "Defect 4");
    let pages = DashboardPages {
        recent: true,
        planned: 2,
        defects: 2,
        ..Default::default()
    };
    let next = store.dashboard_snapshot(today, &pages).unwrap();
    assert!(snapshot.recent.is_empty());
    assert_eq!(next.recent.len(), 5);
    assert_eq!(next.recent[0].task_id, tasks[4].id);
    assert_eq!(next.recent[4].title, "Task 0");
    assert_eq!(next.planned.items.len(), 1);
    assert_eq!(next.planned.items[0].id, tasks[0].id);
    assert_eq!(next.overdue.page, 1);
    assert_eq!(next.overdue.items[0].id, tasks[4].id);
    assert_eq!(next.defects.items[0].id, oldest.summary.id);
    store
        .act_on_defect(
            oldest.summary.id,
            oldest.edit_revision,
            DefectAction::Ignore,
        )
        .unwrap();
    let personal = store
        .advance_task(tasks[0].id, tasks[0].edit_revision, TaskAction::Start)
        .unwrap();
    assert_eq!(first().agent.total, 0);
    store
        .advance_task(personal.id, personal.edit_revision, TaskAction::Complete)
        .unwrap();
    let changed = store.dashboard_snapshot(today, &pages).unwrap();
    assert_eq!((changed.planned.total, changed.planned.page), (4, 1));
    assert_eq!(changed.overdue.total, 4);
    assert_eq!(
        store
            .board_snapshot(None, &filters, &HashMap::new(), BoardScope::Board)
            .unwrap()
            .pending
            .defects,
        4
    );
    assert_eq!((changed.defects.total, changed.defects.page), (4, 1));
    archive_current(&store, personal.id).unwrap();
    let tomorrow = store.dashboard_snapshot("2028-03-01", &pages).unwrap();
    assert_eq!(tomorrow.planned.total, 0);
    assert_eq!(tomorrow.overdue.total, 4);
}

#[test]
fn dashboard_queue_filters_before_paging_and_finds_the_next_remaining_item() {
    use signoff_board::{QueueKey, QueueKind, QueueQuery};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("queue.sqlite3")).unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Queue".into(),
            ..Default::default()
        })
        .unwrap();
    let report = |project_id, n| {
        store
            .create_defect(
                DefectDraft {
                    title: format!("Issue {n}"),
                    description: "Reproduction".into(),
                    project_id,
                    severity: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let unassigned = report(None, 0);
    let issues: Vec<_> = (1..=15).map(|n| report(Some(project.id), n)).collect();
    let queue = |query| {
        store
            .dashboard_snapshot(
                "2028-02-29",
                &DashboardPages {
                    view: signoff_board::DashboardView::Queue,
                    queue: Some(query),
                    ..Default::default()
                },
            )
            .unwrap()
            .queue
            .unwrap()
    };
    let filtered = |after: Option<usize>| {
        queue(QueueQuery {
            kind: Some(QueueKind::NeedsReview),
            project_id: Some(project.id),
            after: after.map(|n| QueueKey {
                attention: false,
                kind: QueueKind::NeedsReview,
                id: issues[n].summary.id,
            }),
            ..Default::default()
        })
    };
    let none = queue(QueueQuery {
        project_id: Some(0),
        ..Default::default()
    });
    assert_eq!(none.group.total, 1);
    assert_eq!(none.group.items[0].id, unassigned.summary.id);
    assert_eq!(filtered(None).group.total, 15);
    assert_eq!(filtered(None).group.pages, 2);
    let resolve = |n: usize| {
        let item = &issues[n];
        store
            .act_on_defect(item.summary.id, item.edit_revision, DefectAction::Ignore)
            .unwrap();
    };
    resolve(12);
    let next = filtered(Some(12));
    assert_eq!(next.group.page, 2);
    assert_eq!(next.group.items[next.next_index].id, issues[13].summary.id);
    // Another reviewer removes a previous entry and the original successor.
    resolve(0);
    resolve(13);
    let moved = filtered(Some(12));
    assert_eq!(moved.group.page, 1);
    assert_eq!(
        moved.group.items[moved.next_index].id,
        issues[14].summary.id
    );
    resolve(14);
    let wrapped = filtered(Some(14));
    assert_eq!(
        wrapped.group.items[wrapped.next_index].id,
        issues[1].summary.id
    );
    assert_eq!(wrapped.group.total, 11);
}

#[test]
fn dashboard_tracks_agent_work_through_review_and_approval() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("dashboard.sqlite3")).unwrap();
    let snapshot = || {
        store
            .dashboard_snapshot("2028-02-29", &DashboardPages::default())
            .unwrap()
    };
    let task = store
        .create("Test", "", vec!["First".into(), "Second".into()])
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let running = snapshot();
    assert_eq!(running.running, 1);
    assert_eq!(running.exceptions, 0);
    assert_eq!(running.agent.total, 1);
    assert_eq!(running.agent.items[0].agent.as_deref(), Some("Codex"));
    assert_eq!(running.review.total, 0);
    assert!(running.recent.is_empty());
    store
        .report_progress(
            task.id,
            &claim,
            &id(),
            "Which configuration?",
            signoff_board::ProgressState::WaitingInput,
        )
        .unwrap();
    let question = snapshot();
    assert_eq!(question.waiting_input, 1);
    assert_eq!(question.running, 0);
    assert_eq!(question.exceptions, 0);
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    let overview = || {
        store
            .dashboard_snapshot(
                "2028-02-29",
                &DashboardPages {
                    recent: true,
                    queue: Some(Default::default()),
                    ..Default::default()
                },
            )
            .unwrap()
    };
    let waiting = overview();
    assert!(waiting.queue.unwrap().group.items.is_empty());
    assert_eq!(
        store.review_queue(&Default::default()).unwrap().group.items[0].id,
        task.id
    );
    // Saved pagination can include sections that are hidden on the current tab.
    use signoff_board::DashboardView::{Agent, Overview, Queue, Report};
    for view in [Overview, Agent, Queue, Report] {
        let selected = store
            .dashboard_snapshot(
                "2028-02-29",
                &DashboardPages {
                    view,
                    recent: true,
                    queue: Some(Default::default()),
                    ..Default::default()
                },
            )
            .unwrap();
        let queue = selected.queue.unwrap().group;
        assert_eq!((queue.total, selected.review.total), (1, 1));
        assert_eq!(!queue.items.is_empty(), view == Queue);
        assert_eq!(!selected.recent.is_empty(), view == Overview);
        let shows_agent = matches!(view, Overview | Agent);
        assert_eq!(!selected.review.items.is_empty(), shows_agent);
        assert_eq!(selected.activity.contains_key(&task.id), shows_agent);
    }
    assert_eq!(
        waiting.recent[0].id,
        submitted.latest_verification_id.unwrap()
    );
    let pending = || {
        store
            .board_snapshot(
                Some(Status::Ready),
                &TaskFilters::default(),
                &HashMap::new(),
                BoardScope::Board,
            )
            .unwrap()
            .pending
    };
    assert_eq!(pending().review, 1);
    assert_eq!(waiting.waiting_input, 0);
    assert_eq!(waiting.agent.total, 0);
    assert_eq!(waiting.review.total, 1);
    assert_eq!(waiting.review.items[0].id, task.id);
    assert!(waiting.review.items[0].submitted_for_review_at.is_some());
    store
        .review(
            task.id,
            submitted.latest_verification_id.unwrap(),
            Decision::Approve,
            "",
        )
        .unwrap();
    assert!(matches!(
        store.review(
            task.id,
            submitted.latest_verification_id.unwrap(),
            Decision::Approve,
            "",
        ),
        Err(Error::Conflict(_))
    ));
    let done = overview();
    assert_eq!(done.review.total, 0);
    assert_eq!(done.queue.unwrap().group.total, 0);
    assert_eq!(done.recent.len(), 5);
    assert_eq!(done.recent[0].kind, "approved");
    assert_eq!(done.recent[1].id, submitted.latest_verification_id.unwrap());
    assert_eq!(pending().review, 0);
}

#[test]
fn handoff_keeps_the_last_progress_when_newer_events_fill_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("handoff.sqlite3")).unwrap();
    let task = store
        .create("Review", "", vec!["First".into(), "Second".into()])
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    store
        .progress(task.id, &claim, &id(), "Running **tests**")
        .unwrap();
    let detail = || store.detail(task.id, None).unwrap();
    let first = detail();
    assert!(first.earlier_progress.is_none());
    let progress = first.events.items[0].id;
    for _ in 0..50 {
        store
            .verify(task.id, &claim, &id(), verify(true, false))
            .unwrap();
    }
    let next = detail();
    assert!(next.events.items.iter().all(|event| event.id > progress));
    assert_eq!(next.earlier_progress.unwrap().id, progress);
    let older = store.detail(task.id, next.events.next_before_id).unwrap();
    assert_eq!(older.events.items[0].id, progress);
    assert!(older.earlier_progress.is_none());
    assert_eq!(
        older.latest_verification.unwrap().id,
        next.latest_verification.unwrap().id
    );
    store.progress(task.id, &claim, &id(), "Resuming").unwrap();
    assert!(detail().earlier_progress.is_none());
}

#[test]
fn dashboard_only_lists_current_interruptions_and_uses_agent_events_for_progress() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("interruptions.sqlite3")).unwrap();
    let snapshot = || {
        store
            .dashboard_snapshot("2028-02-29", &DashboardPages::default())
            .unwrap()
    };
    let task = store
        .create("Review", "", vec!["First".into(), "Second".into()])
        .unwrap();
    assert_eq!(snapshot().interrupted.total, 0);
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let progress = store
        .progress(task.id, &claim, &id(), "Running tests")
        .unwrap();
    store
        .set_today_plan(task.id, progress.edit_revision, "2028-02-29", true)
        .unwrap();
    let running = snapshot();
    assert_eq!(running.activity[&task.id].kind, "progress");
    assert_eq!(running.activity[&task.id].note, "Running tests");
    let claim_event = store
        .detail(task.id, None)
        .unwrap()
        .active_claim_event_id
        .unwrap();
    store
        .release_claim(task.id, claim_event, "Lost session")
        .unwrap();
    let released = snapshot();
    assert_eq!(released.exceptions, 1);
    assert_eq!(released.agent.total, 0);
    assert_eq!(released.interrupted.items[0].id, task.id);
    assert_eq!(released.activity[&task.id].agent, "Codex");
    assert_eq!(released.activity[&task.id].kind, "released");
    assert_eq!(released.activity[&task.id].note, "Lost session");

    let new_claim = id();
    store.claim(task.id, "Another Agent", &new_claim).unwrap();
    assert_eq!(snapshot().interrupted.total, 0);
    store
        .verify(task.id, &new_claim, &id(), verify(false, true))
        .unwrap();
    assert_eq!(snapshot().agent.total, 1);
    let submitted = store
        .verify(task.id, &new_claim, &id(), verify(true, true))
        .unwrap();
    assert_eq!(snapshot().review.total, 1);
    let returned = store
        .review(
            task.id,
            submitted.latest_verification_id.unwrap(),
            Decision::Return,
            "Retry",
        )
        .unwrap();
    let interrupted = snapshot();
    assert_eq!(interrupted.interrupted.total, 1);
    assert_eq!(interrupted.activity[&task.id].agent, "Another Agent");
    assert_eq!(interrupted.activity[&task.id].kind, "returned");
    store
        .advance_task(task.id, returned.edit_revision, TaskAction::Plan)
        .unwrap();
    assert_eq!(snapshot().interrupted.total, 0);
}
