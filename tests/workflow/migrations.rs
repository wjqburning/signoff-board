use super::*;

#[test]
fn releases_a_migrated_claim_and_protects_later_assignments() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("board.sqlite3");
    let old_claim = id();
    let legacy = rusqlite::Connection::open(&path).unwrap();
    legacy
        .execute_batch(include_str!("../../src/schema.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../../src/migrations/002-task-context.sql"))
        .unwrap();
    legacy.pragma_update(None, "user_version", 2).unwrap();
    legacy.execute(
        "INSERT INTO tasks(id, title, description, criteria_json, status, agent, claim_id, created_at, updated_at)
         VALUES (1, 'Existing claim', '', '[\"First\",\"Second\"]', 'in_progress', 'Codex', ?1, '2026-11-01', '2026-11-01')",
        [&old_claim],
    ).unwrap();
    legacy.execute(
        "INSERT INTO task_events(id, task_id, kind, actor, note, request_id, claim_id, created_at)
         VALUES (5, 1, 'claimed', 'Codex', '', ?1, ?1, '2026-11-01')",
        [&old_claim],
    ).unwrap();
    legacy
        .execute(
            "UPDATE sqlite_sequence SET seq = 100 WHERE name = 'task_events'",
            [],
        )
        .unwrap();
    drop(legacy);

    let store = Store::open(&path).unwrap();
    let progress_request = id();
    store
        .progress(1, &old_claim, &progress_request, "Checked first criterion.")
        .unwrap();
    let previous = store
        .verify(1, &old_claim, &id(), verify(true, false))
        .unwrap();
    assert!(previous.latest_verification_id.unwrap() > 100);
    assert_eq!(
        store.detail(1, None).unwrap().active_claim_event_id,
        Some(5)
    );
    assert!(matches!(
        store.release_claim(1, 5, "  "),
        Err(Error::Invalid(_))
    ));
    let ready = store
        .release_claim(1, 5, "Agent stopped. **Resume from evidence.**")
        .unwrap();
    assert_eq!(ready.status, Status::Ready);
    assert!(ready.agent.is_none());

    let detail = store.detail(1, None).unwrap();
    assert_eq!(detail.active_claim_event_id, None);
    assert_eq!(
        detail.latest_verification.unwrap().id,
        previous.latest_verification_id.unwrap()
    );
    let release = detail.latest_release.unwrap();
    assert_eq!(release.kind, "released");
    assert_eq!(release.actor, "Human");
    assert_eq!(release.note, "Agent stopped. **Resume from evidence.**");
    assert_eq!(
        detail
            .events
            .items
            .iter()
            .filter(|event| event.kind == "progress")
            .count(),
        1
    );
    assert!(matches!(
        store.claim(1, "Codex", &old_claim),
        Err(Error::Conflict(_))
    ));

    let new_claim = id();
    store.claim(1, "Codex", &new_claim).unwrap();
    let new_event = store
        .detail(1, None)
        .unwrap()
        .active_claim_event_id
        .unwrap();
    assert_ne!(new_event, 5);
    assert!(matches!(
        store.release_claim(1, 5, "Stale page"),
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        store.progress(1, &old_claim, &progress_request, "Checked first criterion."),
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        store.verify(1, &old_claim, &id(), verify(true, true)),
        Err(Error::Conflict(_))
    ));
    store.progress(1, &new_claim, &id(), "Resumed.").unwrap();
    let verified = store
        .verify(1, &new_claim, &id(), verify(true, true))
        .unwrap();
    assert!(matches!(
        store.release_claim(1, new_event, "Already in review"),
        Err(Error::Conflict(_))
    ));
    assert_eq!(store.detail(1, None).unwrap().active_claim_event_id, None);
    store
        .review(
            1,
            verified.latest_verification_id.unwrap(),
            Decision::Approve,
            "",
        )
        .unwrap();
    let done = store.detail(1, None).unwrap();
    assert_eq!(done.task.status, Status::Done);
    assert_eq!(
        done.events
            .items
            .iter()
            .filter(|event| event.kind == "released")
            .count(),
        1
    );
}

#[test]
fn migration_and_edits_preserve_each_rounds_criteria() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("board.sqlite3");
    let legacy = rusqlite::Connection::open(&path).unwrap();
    legacy
        .execute_batch(include_str!("../../src/schema.sql"))
        .unwrap();
    legacy.pragma_update(None, "user_version", 1).unwrap();
    legacy.execute(
        "INSERT INTO tasks(id, title, description, criteria_json, created_at, updated_at)
         VALUES (1, 'Legacy board', '  indented', '[\"Old A\",\"Old B\"]', '2026-11-01', '2026-11-01')",
        [],
    ).unwrap();
    legacy
        .execute(
            "INSERT INTO task_events(id, task_id, kind, actor, note, data_json, created_at)
         VALUES (1, 1, 'agent_verification', 'Codex', 'Checked', ?1, '2026-11-01')",
            [serde_json::to_string(&verify(true, true)).unwrap()],
        )
        .unwrap();
    legacy
        .execute(
            "UPDATE tasks SET latest_verification_id = 1 WHERE id = 1",
            [],
        )
        .unwrap();
    drop(legacy);

    let store = Store::open(&path).unwrap();
    let draft = TaskDraft {
        title: "Board revised".into(),
        description: "  Markdown kept\n".into(),
        criteria: vec!["Old B".into(), "New C".into()],
    };
    let repository = directory.path().join("work repo");
    let repository = repository.to_str().unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Boards".into(),
            repository: Some(repository.into()),
            default_branch: Some("main".into()),
            notes: "Run cargo test".into(),
            target_environments: vec![],
            environment_branches: Default::default(),
        })
        .unwrap();
    let context = TaskContext {
        branch: Some("feature/board".into()),
        pr_url: Some("https://example.test/pulls/2".into()),
        session_url: Some(format!("codex://threads/{}", id())),
    };
    let revised = store
        .edit_task(
            1,
            0,
            Some(draft.clone()),
            Some(project.id),
            context.clone(),
            Default::default(),
        )
        .unwrap();
    assert_eq!(revised.context, context);
    assert_eq!(revised.project.as_ref().unwrap().id, project.id);
    assert_eq!(
        revised.project.as_ref().unwrap().repository.as_deref(),
        Some(repository)
    );
    assert_eq!(revised.description, draft.description);
    assert!(matches!(
        store.edit_task(1, 0, None, None, TaskContext::default(), Default::default()),
        Err(Error::Conflict(_))
    ));
    let claim = id();
    store.claim(1, "Codex", &claim).unwrap();
    let same = store
        .edit_task(
            1,
            1,
            Some(draft),
            Some(project.id),
            context.clone(),
            Default::default(),
        )
        .unwrap();
    assert!(store.detail(1, None).unwrap().requirements_change.is_none());
    assert_eq!(
        store
            .edit_history(EditTarget::Task(1), None)
            .unwrap()
            .items
            .len(),
        1
    );
    store
        .edit_task(
            1,
            same.edit_revision,
            None,
            Some(project.id),
            context,
            Default::default(),
        )
        .unwrap();
    let done = store.verify(1, &claim, &id(), verify(true, true)).unwrap();

    let reopened = Store::open(&path).unwrap();
    let current = reopened.detail(1, None).unwrap();
    assert_eq!(
        current
            .latest_verification
            .unwrap()
            .verification_criteria
            .unwrap(),
        ["Old B", "New C"]
    );
    let earlier = reopened
        .verification_history(1, done.latest_verification_id.unwrap())
        .unwrap();
    assert_eq!(
        earlier.items[0].verification_criteria.as_deref().unwrap(),
        ["Old A", "Old B"]
    );
    assert!(earlier.items[0].verification_brief.is_none());
    let db = rusqlite::Connection::open(&path).unwrap();
    let snapshots: i64 = db
        .query_row(
            "SELECT count(*) FROM task_events WHERE verification_criteria_json IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(snapshots, 2);
}

#[test]
fn v7_migration_extracts_projects_and_project_crud_stays_consistent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("legacy-v6.sqlite3");
    let legacy = rusqlite::Connection::open(&path).unwrap();
    legacy
        .execute_batch(include_str!("../../src/schema.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../../src/migrations/002-task-context.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../../src/migrations/003-release-claim.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../../src/migrations/004-task-archive.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../../src/migrations/005-task-source.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../../src/migrations/006-codex-launch.sql"))
        .unwrap();
    legacy.pragma_update(None, "user_version", 6).unwrap();

    for (id, title, project, repository) in [
        (1, "Named with repo", Some("Board"), Some("/tmp/board")),
        (2, "Named without repo", Some("board"), None),
        (3, "Repo only A", None, Some("/Users/dev/signoff-board")),
        (4, "Repo only B", None, Some("/Users/dev/signoff-board/")),
        (
            5,
            "Repo name collision",
            None,
            Some("https://github.com/org/signoff-board.git"),
        ),
        (6, "Unassigned task", None, None),
    ] {
        legacy
            .execute(
                "INSERT INTO tasks (id, title, description, criteria_json, project, repository, created_at, updated_at)
                 VALUES (?1, ?2, '', '[\"Check\"]', ?3, ?4, '2026-12-01', '2026-12-01')",
                rusqlite::params![id, title, project, repository],
            )
            .unwrap();
    }
    drop(legacy);

    let store = Store::open(&path).unwrap();
    let projects = store.list_projects().unwrap();
    assert_eq!(projects.len(), 3);

    let t1 = store.detail(1, None).unwrap().task;
    let t2 = store.detail(2, None).unwrap().task;
    let t3 = store.detail(3, None).unwrap().task;
    let t4 = store.detail(4, None).unwrap().task;
    let t5 = store.detail(5, None).unwrap().task;
    let t6 = store.detail(6, None).unwrap().task;

    assert_eq!(
        t1.project.as_ref().unwrap().id,
        t2.project.as_ref().unwrap().id
    );
    assert_eq!(
        t1.project.as_ref().unwrap().repository.as_deref(),
        Some("/tmp/board")
    );
    assert_eq!(t1.project.as_ref().unwrap().task_count, 2);

    assert_eq!(
        t3.project.as_ref().unwrap().id,
        t4.project.as_ref().unwrap().id
    );
    assert_eq!(t3.project.as_ref().unwrap().name, "signoff-board");
    assert_eq!(t3.project.as_ref().unwrap().task_count, 2);

    assert_eq!(t5.project.as_ref().unwrap().name, "signoff-board (2)");
    assert_eq!(
        t5.project.as_ref().unwrap().repository.as_deref(),
        Some("https://github.com/org/signoff-board.git")
    );
    assert!(t6.project.is_none());

    // Duplicate name check (case-insensitive).
    assert!(matches!(
        store.create_project(ProjectDraft {
            name: "SIGNOFF-BOARD".into(),
            ..ProjectDraft::default()
        }),
        Err(Error::Conflict(_))
    ));

    // Updating a project immediately reflects on all linked tasks.
    let repository = directory.path().join("signoff-app");
    let updated = store
        .update_project(
            t3.project.as_ref().unwrap().id,
            &t3.project.as_ref().unwrap().updated_at,
            ProjectDraft {
                name: "Signoff App".into(),
                repository: Some(repository.to_str().unwrap().into()),
                default_branch: Some("main".into()),
                notes: "Run cargo test".into(),
                target_environments: vec![],
                environment_branches: Default::default(),
            },
        )
        .unwrap();
    assert_eq!(updated.task_count, 2);
    let refreshed_t4 = store.detail(4, None).unwrap().task;
    assert_eq!(refreshed_t4.project.as_ref().unwrap().name, "Signoff App");
    assert_eq!(
        refreshed_t4
            .project
            .as_ref()
            .unwrap()
            .default_branch
            .as_deref(),
        Some("main")
    );

    // Deleting a project keeps linked tasks and sets project to None.
    store
        .delete_project(updated.id, &updated.updated_at)
        .unwrap();
    let unlinked_t4 = store.detail(4, None).unwrap().task;
    assert!(unlinked_t4.project.is_none());
    assert_eq!(unlinked_t4.title, "Repo only B");

    // Legacy columns were dropped cleanly.
    let db = rusqlite::Connection::open(&path).unwrap();
    let columns: Vec<String> = db
        .prepare("PRAGMA table_info(tasks)")
        .unwrap()
        .query_map([], |row| row.get(1))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(!columns.contains(&"project".to_owned()));
    assert!(!columns.contains(&"repository".to_owned()));
}
