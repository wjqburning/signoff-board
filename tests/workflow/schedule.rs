use super::*;

#[test]
fn ready_and_today_plan_pagination_order_by_priority_then_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("board.sqlite3")).unwrap();
    let today = "2028-02-29";
    let mut cards = Vec::new();
    for index in 0..57 {
        let priority = [Priority::Low, Priority::Normal, Priority::High][index % 3];
        let task = store
            .create_task(
                TaskDraft {
                    title: format!("Task {index}"),
                    description: String::new(),
                    criteria: vec!["Check".into()],
                },
                None,
                TaskContext::default(),
                None,
                TaskPlacement {
                    status: InitialStatus::Ready,
                    priority,
                    planned_date: Some(today.into()),
                    ..TaskPlacement::default()
                },
                Default::default(),
            )
            .unwrap();
        cards.push((priority, task.id));
    }
    let revised = store
        .edit_task(
            cards[0].1,
            0,
            None,
            None,
            TaskContext::default(),
            TaskEditOptions {
                priority: Some(Priority::High),
                ..Default::default()
            },
        )
        .unwrap();
    cards[0].0 = revised.priority;
    cards.sort_by_key(|&(priority, id)| std::cmp::Reverse((priority as i64, id)));

    let filters = TaskFilters::default();
    let ready = |before| store.list(Status::Ready, before).unwrap();
    let planned = |before| {
        store
            .list_due_tasks(today, DuePeriod::PlannedToday, before, &filters)
            .unwrap()
    };
    let first_ready = ready(None);
    let first_planned = planned(None);
    for (first, next) in [
        (&first_ready, ready(first_ready.next_before_id)),
        (&first_planned, planned(first_planned.next_before_id)),
    ] {
        assert_eq!(first.items.len(), 50);
        assert!(next.next_before_id.is_none());
        let visible: Vec<_> = first
            .items
            .iter()
            .chain(&next.items)
            .map(|task| (task.priority, task.id))
            .collect();
        assert_eq!(visible, cards);
    }
}

#[test]
fn today_plan_is_independent_of_deadlines_and_task_progress() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("today.sqlite3")).unwrap();
    let today = "2028-02-29";
    let create = |title: &str, planned: &str, due: Option<&str>, priority| {
        store.create_task(
            TaskDraft {
                title: title.into(),
                description: String::new(),
                criteria: vec![],
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement {
                status: InitialStatus::Planned,
                priority,
                planned_date: Some(planned.into()),
                due_date: due.map(str::to_owned),
                ..TaskPlacement::default()
            },
            Default::default(),
        )
    };
    assert!(matches!(
        create("Invalid", "2027-02-29", None, Priority::High),
        Err(Error::Invalid(_))
    ));
    let flexible = create("Flexible", today, None, Priority::High).unwrap();
    let due = create("Deadline", today, Some(today), Priority::Low).unwrap();
    let late = create("Late", "2028-03-01", Some("2028-02-28"), Priority::Normal).unwrap();
    let ids = |period| {
        store
            .list_due_tasks(today, period, None, &TaskFilters::default())
            .unwrap()
            .items
            .into_iter()
            .map(|task| task.id)
            .collect::<Vec<_>>()
    };
    assert!(flexible.due_date.is_none());
    assert_eq!(ids(DuePeriod::PlannedToday), [flexible.id, due.id]);
    assert_eq!(ids(DuePeriod::DueToday), [due.id]);
    assert_eq!(ids(DuePeriod::Overdue), [late.id]);
    let calendar = store
        .calendar_snapshot(today, &TaskFilters::default(), 1)
        .unwrap();
    let day = calendar.days.iter().find(|d| d.date == today).unwrap();
    assert_eq!(day.planned.as_ref().unwrap().count, 2);
    assert_eq!(day.planned.as_ref().unwrap().id, flexible.id);
    assert_eq!(day.due.as_ref().unwrap().count, 1);
    assert_eq!(day.due.as_ref().unwrap().id, due.id);
    assert_eq!(
        calendar
            .page
            .items
            .iter()
            .map(|task| task.id)
            .collect::<Vec<_>>(),
        [flexible.id, due.id]
    );

    assert!(matches!(
        store.set_today_plan(late.id, late.edit_revision, today, false),
        Err(Error::Conflict(_))
    ));
    let moved = store
        .set_today_plan(late.id, late.edit_revision, today, true)
        .unwrap();
    assert_eq!(moved.status, late.status);
    assert_eq!(moved.due_date, late.due_date);
    assert_eq!(moved.planned_date.as_deref(), Some(today));
    assert!(matches!(
        store.set_today_plan(late.id, late.edit_revision, today, false),
        Err(Error::Conflict(_))
    ));
    let snapshot = store
        .today_snapshot(
            today,
            &TaskFilters {
                query: Some("Late".into()),
                ..Default::default()
            },
            &HashMap::new(),
        )
        .unwrap();
    let plan = snapshot
        .lanes
        .iter()
        .find(|lane| lane.period == DuePeriod::PlannedToday)
        .unwrap();
    assert_eq!(plan.page.items.len(), 1);
    let card = &plan.page.items[0];
    assert_eq!(card.planned_date, moved.planned_date);
    assert_eq!(card.edit_revision, moved.edit_revision);
    let removed = store
        .set_today_plan(card.id, card.edit_revision, today, false)
        .unwrap();
    assert!(removed.planned_date.is_none());
    assert_eq!(removed.due_date, late.due_date);
    assert_eq!(ids(DuePeriod::Overdue), [late.id]);

    let edit = |revision, json| {
        store.edit_task(
            due.id,
            revision,
            None,
            None,
            TaskContext::default(),
            TaskEditOptions {
                schedule: Some(serde_json::from_str(json).unwrap()),
                ..Default::default()
            },
        )
    };
    assert!(matches!(
        edit(due.edit_revision, r#"{"planned_date":"2028-02-30"}"#),
        Err(Error::Invalid(_))
    ));
    let no_deadline = edit(due.edit_revision, r#"{"due_date":null}"#).unwrap();
    assert!(no_deadline.due_date.is_none());
    assert_eq!(no_deadline.planned_date.as_deref(), Some(today));
    let rescheduled = edit(no_deadline.edit_revision, r#"{"due_date":"2028-03-10"}"#).unwrap();
    let unplanned = edit(rescheduled.edit_revision, r#"{"planned_date":null}"#).unwrap();
    assert!(unplanned.planned_date.is_none());
    assert_eq!(unplanned.due_date.as_deref(), Some("2028-03-10"));

    let started = store
        .advance_task(flexible.id, flexible.edit_revision, TaskAction::Start)
        .unwrap();
    assert_eq!(ids(DuePeriod::PlannedToday), [flexible.id]);
    let done = store
        .advance_task(started.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    assert!(ids(DuePeriod::PlannedToday).is_empty());
    assert!(matches!(
        store.set_today_plan(done.id, done.edit_revision, today, true),
        Err(Error::Conflict(_))
    ));
}

#[test]
fn deadline_views_use_calendar_dates_and_only_list_unfinished_tasks() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("deadlines.sqlite3")).unwrap();
    let create = |title: &str, due_date: Option<&str>, priority| {
        store.create_task(
            TaskDraft {
                title: title.into(),
                description: String::new(),
                criteria: vec![],
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement {
                status: InitialStatus::Planned,
                due_date: due_date.map(str::to_string),
                priority,
                ..TaskPlacement::default()
            },
            Default::default(),
        )
    };
    let local_date = "2028-02-29";
    let old = create("Oldest", Some("2028-02-25"), Priority::Low).unwrap();
    let late = create("Recent overdue", Some("2028-02-28"), Priority::High).unwrap();
    let due = create("Due today", Some(local_date), Priority::Normal).unwrap();
    let completed = create("Completed today", Some(local_date), Priority::High).unwrap();
    let started = store
        .advance_task(completed.id, completed.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(started.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    create("Tomorrow", Some("2028-03-01"), Priority::High).unwrap();
    create("No date", None, Priority::High).unwrap();
    for invalid in [
        "2027-02-29",
        "2028-2-01",
        "2028-02-30",
        "2028-02-29T10:00:00Z",
        "0000-01-01",
    ] {
        assert!(
            matches!(
                create("Invalid", Some(invalid), Priority::Normal),
                Err(Error::Invalid(_))
            ),
            "{invalid}"
        );
    }
    let snapshot = |date| {
        store
            .today_snapshot(date, &TaskFilters::default(), &HashMap::new())
            .unwrap()
    };
    let ids = |snapshot: &signoff_board::DeadlineSnapshot<signoff_board::DueLane>, period| {
        snapshot
            .lanes
            .iter()
            .find(|lane| lane.period == period)
            .unwrap()
            .page
            .items
            .iter()
            .map(|task| task.id)
            .collect::<Vec<_>>()
    };
    let today = snapshot(local_date);
    assert_eq!(ids(&today, DuePeriod::Overdue), [old.id, late.id]);
    assert_eq!(ids(&today, DuePeriod::DueToday), [due.id]);
    assert!(ids(&snapshot("2028-03-01"), DuePeriod::Overdue).contains(&due.id));

    let edited = store
        .edit_task(
            due.id,
            due.edit_revision,
            None,
            None,
            TaskContext::default(),
            TaskEditOptions {
                priority: Some(Priority::High),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(edited.due_date.as_deref(), Some(local_date));
    let clear = || TaskEditOptions {
        tags: None,
        attachments: Default::default(),
        priority: None,
        schedule: Some(TaskSchedule {
            due_date: Some(None),
            ..TaskSchedule::default()
        }),
    };
    assert!(matches!(
        store.edit_task(
            due.id,
            due.edit_revision,
            None,
            None,
            TaskContext::default(),
            clear()
        ),
        Err(Error::Conflict(_))
    ));
    let cleared = store
        .edit_task(
            edited.id,
            edited.edit_revision,
            None,
            None,
            TaskContext::default(),
            clear(),
        )
        .unwrap();
    assert!(cleared.due_date.is_none());
    assert!(ids(&snapshot(local_date), DuePeriod::DueToday).is_empty());

    for index in 0..52 {
        create(
            &format!("Page card {index}"),
            Some(local_date),
            Priority::Normal,
        )
        .unwrap();
    }
    let filters = TaskFilters {
        query: Some("Page card".into()),
        ..TaskFilters::default()
    };
    let page = store
        .list_due_tasks(local_date, DuePeriod::DueToday, None, &filters)
        .unwrap();
    let next = store
        .list_due_tasks(
            local_date,
            DuePeriod::DueToday,
            page.next_before_id,
            &filters,
        )
        .unwrap();
    assert_eq!(page.items.len(), 50);
    assert_eq!(next.items.len(), 2);
    assert!(next.next_before_id.is_none());
    assert!(page.items.last().unwrap().id > next.items[0].id);
    let week = store
        .week_snapshot(
            local_date,
            &filters,
            &HashMap::from([(local_date.into(), 2)]),
        )
        .unwrap();
    assert_eq!(week.lanes.len(), 1);
    assert_eq!(week.lanes[0].date, local_date);
    assert_eq!(week.lanes[0].page.items.len(), 52);
    assert!(week.lanes[0].page.next_before_id.is_none());
    let leap_month = store
        .calendar_snapshot(local_date, &TaskFilters::default(), 1)
        .unwrap();
    assert_eq!(
        leap_month
            .days
            .iter()
            .map(|day| (day.date.as_str(), day.due.as_ref().unwrap().count))
            .collect::<Vec<_>>(),
        [("2028-02-25", 1), ("2028-02-28", 1), (local_date, 52)]
    );
    assert_eq!(leap_month.page.items.len(), 50);
    assert_eq!(leap_month.page.next_before_id, page.next_before_id);
    let expanded = store.calendar_snapshot(local_date, &filters, 2).unwrap();
    assert_eq!(expanded.days.len(), 1);
    assert_eq!(expanded.days[0].due.as_ref().unwrap().count, 52);
    assert_eq!(expanded.page.items.len(), 52);
    assert!(expanded.page.next_before_id.is_none());

    // A planned-only task on the second page must survive the deadline filter and cursor.
    let extra = create("Page card planned only", None, Priority::Low).unwrap();
    let extra = store
        .set_today_plan(extra.id, extra.edit_revision, local_date, true)
        .unwrap();
    let mixed = store.calendar_snapshot(local_date, &filters, 2).unwrap();
    let day = &mixed.days[0];
    assert_eq!(day.planned.as_ref().unwrap().id, extra.id);
    assert_eq!(day.due.as_ref().unwrap().count, 52);
    assert_eq!(mixed.page.items.len(), 53);
    assert_eq!(mixed.page.items.last().unwrap().id, extra.id);
    assert!(mixed.page.next_before_id.is_none());

    // Editing either marker preserves the other date and invalidates the old markers.
    let with_deadline = store
        .edit_task_card(
            extra.id,
            extra.edit_revision,
            CardChanges {
                priority: None,
                due_date: Some(Some(local_date.into())),
            },
        )
        .unwrap();
    assert!(matches!(
        store.set_today_plan(extra.id, extra.edit_revision, "2028-03-01", true),
        Err(Error::Conflict(_))
    ));
    let moved = store
        .set_today_plan(extra.id, with_deadline.edit_revision, "2028-03-01", true)
        .unwrap();
    let feb = store.calendar_snapshot(local_date, &filters, 2).unwrap();
    assert!(feb.days[0].planned.is_none());
    assert_eq!(feb.days[0].due.as_ref().unwrap().count, 53);
    let march = store.calendar_snapshot("2028-03-01", &filters, 1).unwrap();
    let plan = march.days[0].planned.as_ref().unwrap();
    assert_eq!(
        (plan.id, plan.edit_revision),
        (extra.id, moved.edit_revision)
    );
    assert!(march.days[0].due.is_none());
    assert_eq!(march.page.items[0].due_date.as_deref(), Some(local_date));
}

#[test]
fn week_groups_open_deadlines_monday_through_sunday_across_years() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("week.sqlite3")).unwrap();
    let create = |title: &str, date: &str| {
        store
            .create_task(
                TaskDraft {
                    title: title.into(),
                    description: String::new(),
                    criteria: vec![],
                },
                None,
                TaskContext::default(),
                None,
                TaskPlacement {
                    status: InitialStatus::Planned,
                    due_date: Some(date.into()),
                    ..TaskPlacement::default()
                },
                Default::default(),
            )
            .unwrap()
    };
    create("Previous Sunday", "2026-12-27");
    let monday = create("Monday", "2026-12-28");
    let friday = create("Friday", "2027-01-01");
    let another_friday = create("Another Friday", "2027-01-01");
    let sunday = create("Sunday", "2027-01-03");
    let next_monday = create("Next Monday", "2027-01-04");
    let completed = create("Completed Wednesday", "2026-12-30");
    let started = store
        .advance_task(completed.id, completed.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(started.id, started.edit_revision, TaskAction::Complete)
        .unwrap();

    let snapshot = |date, filters: &TaskFilters| {
        store
            .week_snapshot(date, filters, &HashMap::new())
            .unwrap()
            .lanes
            .into_iter()
            .map(|lane| {
                (
                    lane.date,
                    lane.page
                        .items
                        .iter()
                        .map(|task| task.id)
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    let expected = vec![
        ("2026-12-28".into(), vec![monday.id]),
        ("2027-01-01".into(), vec![another_friday.id, friday.id]),
        ("2027-01-03".into(), vec![sunday.id]),
    ];
    let all = TaskFilters::default();
    assert_eq!(snapshot("2026-12-28", &all), expected);
    assert_eq!(snapshot("2027-01-03", &all), expected);
    assert_eq!(
        snapshot("2027-01-04", &all),
        [("2027-01-04".into(), vec![next_monday.id])]
    );
    let filtered = TaskFilters {
        query: Some("Another".into()),
        ..TaskFilters::default()
    };
    assert_eq!(
        snapshot("2027-01-01", &filtered),
        [("2027-01-01".into(), vec![another_friday.id])]
    );
    let december = store.calendar_snapshot("2026-12-31", &all, 1).unwrap();
    assert_eq!(
        december
            .days
            .iter()
            .map(|day| day.date.as_str())
            .collect::<Vec<_>>(),
        ["2026-12-27", "2026-12-28"]
    );
    assert!(december.page.items.is_empty());
    let january = store.calendar_snapshot("2027-01-01", &filtered, 1).unwrap();
    assert_eq!(january.days.len(), 1);
    assert_eq!(january.days[0].date, "2027-01-01");
    assert_eq!(january.days[0].due.as_ref().unwrap().count, 1);
    assert_eq!(january.page.items[0].id, another_friday.id);
}

#[test]
fn tag_filters_match_whole_names_across_pages_projects_deadlines_and_archive() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("filter.sqlite3")).unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Client".into(),
            ..Default::default()
        })
        .unwrap();
    let date = "2028-02-29";
    let create = |tag: &str, project_id| {
        store
            .create_task(
                TaskDraft {
                    title: "Tag check".into(),
                    description: String::new(),
                    criteria: vec![],
                },
                project_id,
                TaskContext::default(),
                None,
                TaskPlacement {
                    tags: vec![tag.into(), "开发".into()],
                    planned_date: Some(date.into()),
                    due_date: Some(date.into()),
                    status: InitialStatus::Planned,
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap()
    };
    let oldest = create("UI", Some(project.id));
    for _ in 0..12 {
        create("ui", Some(project.id));
    }
    create("UI-extra", Some(project.id));
    create("Other", None);
    let filters = TaskFilters {
        tag: Some("ui".into()),
        project_id: Some(project.id),
        query: Some("check".into()),
        ..Default::default()
    };
    let board = store
        .board_snapshot(
            Some(Status::Planned),
            &filters,
            &HashMap::new(),
            BoardScope::Board,
        )
        .unwrap();
    assert_eq!(board.tags, ["Other", "UI", "UI-extra", "开发"]);
    assert_eq!(board.lanes[0].page.items.len(), 13);
    assert_eq!(board.lanes[0].page.items[0].tags, ["UI", "开发"]);
    let day = store.calendar_snapshot(date, &filters, 1).unwrap();
    assert_eq!(day.days[0].due.as_ref().unwrap().count, 13);
    assert_eq!(day.page.items.len(), 13);
    assert_eq!(
        store
            .week_snapshot(date, &filters, &HashMap::default())
            .unwrap()
            .lanes[0]
            .page
            .items
            .len(),
        13
    );
    assert_eq!(
        store
            .list_due_tasks(date, DuePeriod::PlannedToday, None, &filters)
            .unwrap()
            .items
            .len(),
        13
    );
    let project_filters = ProjectFilters {
        tag: filters.tag.clone(),
        priority: Some(Priority::Normal),
        ..Default::default()
    };
    let page = store
        .project_snapshot(project.id, None, None, &project_filters)
        .unwrap();
    assert_eq!(page.tags, ["UI", "UI-extra", "开发"]);
    assert_eq!(page.task_count, 13);
    assert_eq!(page.tasks.items.len(), 12);
    let next = store
        .project_snapshot(
            project.id,
            page.tasks.next_before_id,
            None,
            &project_filters,
        )
        .unwrap();
    assert_eq!(next.tasks.items.len(), 1);
    assert_eq!(next.tasks.items[0].id, oldest.id);
    let started = store
        .advance_task(oldest.id, oldest.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(oldest.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    let archived = archive_current(&store, oldest.id).unwrap();
    let page = store.list_archived(None, &filters).unwrap();
    assert_eq!(page.items[0].tags, oldest.tags);
    store
        .delete_archived_task(oldest.id, archived.edit_revision)
        .unwrap();
    assert!(
        store
            .list_archived(None, &filters)
            .unwrap()
            .items
            .is_empty()
    );
}
