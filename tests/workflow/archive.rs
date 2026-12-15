use super::*;

#[test]
fn global_search_ranks_all_kinds_and_pages_archived_and_active_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("search.sqlite3")).unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Orbit".into(),
            notes: "项目备注".into(),
            repository: Some("https://example.org/sample-repo".into()),
            ..ProjectDraft::default()
        })
        .unwrap();
    let task = store
        .create("Orbit release", "中文_100%", vec!["Test".into()])
        .unwrap();
    let defect = store
        .create_defect(
            DefectDraft {
                title: "Bug".into(),
                description: "Orbit issue".into(),
                project_id: Some(project.id),
                severity: None,
            },
            Default::default(),
        )
        .unwrap();
    let search = |query: &str| store.global_search(query, 1).unwrap().items;
    assert!(search("  ").is_empty());
    assert!(store.global_search(&"a".repeat(161), 1).is_err());
    assert!(matches!(&search(" ORBIT ")[..], [
        SearchHit::Project { id: p, .. },
        SearchHit::Task { id: t, archived: false, .. },
        SearchHit::Defect { id: d, status: DefectStatus::NeedsReview, project: Some(name), .. }
    ] if *p == project.id && *t == task.id && *d == defect.summary.id && name == "Orbit"));
    for query in ["项目备注", "sample-repo"] {
        assert!(matches!(&search(query)[..], [SearchHit::Project { .. }]));
    }
    assert!(
        search(&format!("#{}", task.id))
            .iter()
            .any(|hit| matches!(hit, SearchHit::Task { id, .. } if *id == task.id))
    );
    let started = store
        .advance_task(task.id, task.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    archive_current(&store, task.id).unwrap();
    assert!(matches!(
        &search("_100%")[..],
        [SearchHit::Task { archived: true, .. }]
    ));
    assert!(search("_%").is_empty());

    for i in 0..21 {
        store
            .create(&format!("Paged task {i}"), "", vec!["Test".into()])
            .unwrap();
    }
    let first = store.global_search("paged", 1).unwrap();
    let second = store.global_search("paged", 2).unwrap();
    assert_eq!(first.items.len(), 20);
    assert!(first.has_more && !second.has_more);
    assert!(
        matches!(&second.items[..], [SearchHit::Task { title, .. }] if title == "Paged task 0")
    );
}

#[test]
fn archives_only_completed_tasks_and_preserves_their_history() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("archive.sqlite3");
    let store = Store::open(&path).unwrap();
    let task = store
        .create(
            "Completed work",
            "# Original description",
            vec!["A".into(), "B".into()],
        )
        .unwrap();
    assert!(matches!(
        archive_current(&store, task.id),
        Err(Error::Conflict(_))
    ));
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    store
        .progress(task.id, &claim, &id(), "Ran the first tests.")
        .unwrap();
    store
        .verify(task.id, &claim, &id(), verify(true, false))
        .unwrap();
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    let verification_id = submitted.latest_verification_id.unwrap();
    assert!(matches!(
        archive_current(&store, task.id),
        Err(Error::Conflict(_))
    ));
    store
        .review(task.id, verification_id, Decision::Approve, "Looks good.")
        .unwrap();
    let original = store.detail(task.id, None).unwrap();
    assert_eq!(store.list(Status::Done, None).unwrap().items[0].id, task.id);

    let archived = archive_current(&store, task.id).unwrap();
    assert_eq!(archived.status, Status::Done);
    assert!(archived.archived_at.is_some());
    assert_eq!(
        archive_current(&store, task.id).unwrap().archived_at,
        archived.archived_at
    );
    assert!(store.list(Status::Done, None).unwrap().items.is_empty());
    assert!(
        store
            .board()
            .unwrap()
            .iter()
            .all(|lane| lane.page.items.is_empty())
    );
    assert!(matches!(
        store.edit_task(
            task.id,
            0,
            None,
            None,
            TaskContext::default(),
            Default::default()
        ),
        Err(Error::Conflict(_))
    ));

    let reopened = Store::open(&path).unwrap();
    let archive = reopened
        .list_archived(None, &TaskFilters::default())
        .unwrap();
    assert_eq!(archive.items[0].archived_at, archived.archived_at);
    let detail = reopened.detail(task.id, None).unwrap();
    assert_eq!(detail.task.description, original.task.description);
    assert_eq!(detail.latest_verification.unwrap().id, verification_id);
    assert_eq!(
        serde_json::to_value(detail.events).unwrap(),
        serde_json::to_value(&original.events).unwrap()
    );
    assert_eq!(
        reopened
            .verification_history(task.id, verification_id)
            .unwrap()
            .items
            .len(),
        1
    );

    let restored = reopened
        .unarchive_task(task.id, archived.edit_revision)
        .unwrap();
    assert!(restored.archived_at.is_none());
    assert_eq!(restored.status, Status::Done);
    assert_eq!(
        reopened.list(Status::Done, None).unwrap().items[0].id,
        task.id
    );
    assert!(
        reopened
            .list_archived(None, &TaskFilters::default())
            .unwrap()
            .items
            .is_empty()
    );
    let restored_detail = reopened.detail(task.id, None).unwrap();
    assert_eq!(
        restored_detail.latest_verification.unwrap().id,
        verification_id
    );
    assert_eq!(
        serde_json::to_value(restored_detail.events).unwrap(),
        serde_json::to_value(&original.events).unwrap()
    );
}

#[test]
fn archive_cursor_uses_timestamp_and_id_with_filters() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("archive-pages.sqlite3");
    let store = Store::open(&path).unwrap();
    let seed = rusqlite::Connection::open(&path).unwrap();
    let boards = store
        .create_project(ProjectDraft {
            name: "Boards".into(),
            ..ProjectDraft::default()
        })
        .unwrap();
    let other = store
        .create_project(ProjectDraft {
            name: "Other".into(),
            ..ProjectDraft::default()
        })
        .unwrap();
    for number in 1..=55 {
        let project_id = if number == 55 { other.id } else { boards.id };
        let task = store
            .create_task(
                TaskDraft {
                    title: format!("Example {number}"),
                    description: String::new(),
                    criteria: vec!["A".into(), "B".into()],
                },
                Some(project_id),
                TaskContext::default(),
                None,
                Default::default(),
                Default::default(),
            )
            .unwrap();
        let claim = id();
        store.claim(task.id, "Codex", &claim).unwrap();
        let verified = store
            .verify(task.id, &claim, &id(), verify(true, true))
            .unwrap();
        store
            .review(
                task.id,
                verified.latest_verification_id.unwrap(),
                Decision::Approve,
                "",
            )
            .unwrap();
        archive_current(&store, task.id).unwrap();
        // The oldest task was archived last. The other tasks share a timestamp.
        let archived_at = if number == 1 {
            "2026-12-11T09:00:02.000Z"
        } else {
            "2026-12-11T09:00:01.000Z"
        };
        seed.execute(
            "UPDATE tasks SET archived_at = ?2 WHERE id = ?1",
            rusqlite::params![task.id, archived_at],
        )
        .unwrap();
    }
    let filters = TaskFilters {
        tag: None,
        query: Some("example".into()),
        project_id: Some(boards.id),
        agent: Some("Codex".into()),
    };
    let first = store.list_archived(None, &filters).unwrap();
    assert_eq!(first.items.len(), 50);
    assert!(first.next_before_id.is_some());
    let last = store.list_archived(first.next_before_id, &filters).unwrap();
    assert_eq!(last.next_before_id, None);
    let ids: Vec<_> = first
        .items
        .iter()
        .chain(&last.items)
        .map(|task| task.id)
        .collect();
    assert_eq!(
        ids,
        std::iter::once(1).chain((2..=54).rev()).collect::<Vec<_>>()
    );
}
