use super::*;

#[test]
fn task_graph_separates_families_and_counts_each_blocked_task_once() {
    use signoff_board::task_graph::CriticalPrerequisite;

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("graph.sqlite3")).unwrap();
    let create = |title| store.create(title, "", vec!["Check".into()]).unwrap();
    let parent = create("Release");
    let root = store
        .create_task(
            TaskDraft {
                title: "Design".into(),
                description: String::new(),
                criteria: vec!["Check".into()],
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement {
                parent_task_id: Some(parent.id),
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    let left = create("API");
    let right = create("UI");
    let unrelated = create("Other");
    assert!(matches!(store.task_graph(-1), Err(Error::NotFound(_))));
    assert!(store.task_graph(root.id).unwrap().critical.is_empty());
    assert_eq!(store.task_graph(unrelated.id).unwrap().tasks.len(), 1);
    for (from, to) in [
        (root.id, left.id),
        (root.id, right.id),
        (left.id, parent.id),
        (right.id, parent.id),
    ] {
        store
            .update_dependency(to, from, DependencyAction::Add)
            .unwrap();
    }
    for id in [root.id, parent.id, right.id] {
        let graph = store.task_graph(id).unwrap();
        assert!(!graph.truncated);
        assert_eq!(graph.tasks.len(), 4);
        assert_eq!(graph.tasks[0].prerequisite_ids, [left.id, right.id]);
        assert_eq!(graph.tasks[1].parent_id, Some(parent.id));
        assert_eq!(
            graph.critical,
            [CriticalPrerequisite {
                task_id: root.id,
                affected: 3
            }]
        );
    }
    let started = store
        .advance_task(root.id, root.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(root.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    let graph = store.task_graph(parent.id).unwrap();
    assert_eq!(
        graph.critical,
        [left.id, right.id].map(|task_id| CriticalPrerequisite {
            task_id,
            affected: 1
        })
    );
    assert!(!graph.tasks[2].blocked);
    assert_eq!(graph.tasks[2].prerequisite_ids, [root.id]);
}

#[test]
fn task_graph_truncation_does_not_invent_a_root_at_the_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("chain.sqlite3")).unwrap();
    let mut last = store.create("First", "", vec!["Check".into()]).unwrap().id;
    for i in 1..82 {
        let next = store
            .create(&format!("Step {i}"), "", vec!["Check".into()])
            .unwrap()
            .id;
        store
            .update_dependency(next, last, DependencyAction::Add)
            .unwrap();
        last = next;
    }
    let graph = store.task_graph(last).unwrap();
    assert!(graph.truncated);
    assert_eq!(graph.tasks.len(), 80);
    assert_eq!(graph.tasks.last().unwrap().task.id, last);
    assert!(graph.tasks.first().unwrap().prerequisite_ids.is_empty());
    assert!(graph.tasks.iter().all(|node| node.blocked));
    assert!(graph.critical.is_empty());
}

#[test]
fn subtasks_and_prerequisites_keep_their_own_lifecycles() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("relationships.sqlite3");
    let store = Store::open(&path).unwrap();
    let draft = |title: &str| TaskDraft {
        title: title.into(),
        description: String::new(),
        criteria: vec!["One".into(), "Two".into()],
    };
    let parent = store
        .create_task(
            draft("Parent"),
            None,
            TaskContext::default(),
            None,
            Default::default(),
            Default::default(),
        )
        .unwrap();
    let create_child = |title: &str, parent_task_id| {
        store.create_task(
            draft(title),
            None,
            TaskContext::default(),
            None,
            TaskPlacement {
                parent_task_id: Some(parent_task_id),
                ..TaskPlacement::default()
            },
            Default::default(),
        )
    };
    assert!(matches!(
        create_child("Missing parent", parent.id + 100),
        Err(Error::NotFound(_))
    ));
    let first = create_child("First prerequisite", parent.id).unwrap();
    let second = create_child("Second prerequisite", parent.id).unwrap();
    assert_eq!(
        store
            .detail(first.id, None)
            .unwrap()
            .relations
            .parent
            .unwrap()
            .id,
        parent.id
    );
    assert_eq!(
        store
            .detail(parent.id, None)
            .unwrap()
            .relations
            .children
            .len(),
        2
    );
    assert!(
        store
            .detail(first.id, None)
            .unwrap()
            .relations
            .prerequisites
            .is_empty()
    );
    let target = store
        .create_task(
            draft("Dependent task"),
            None,
            TaskContext::default(),
            None,
            Default::default(),
            Default::default(),
        )
        .unwrap();
    let add = DependencyAction::Add;
    store.update_dependency(target.id, first.id, add).unwrap();
    store.update_dependency(target.id, first.id, add).unwrap();
    store.update_dependency(target.id, second.id, add).unwrap();
    assert!(matches!(
        store.update_dependency(first.id, first.id, add),
        Err(Error::Conflict(_))
    ));
    store.update_dependency(second.id, parent.id, add).unwrap();
    assert!(matches!(
        store.update_dependency(parent.id, target.id, add),
        Err(Error::Conflict(_))
    ));
    store
        .update_dependency(second.id, parent.id, DependencyAction::Remove)
        .unwrap();
    let visible = store.list(Status::Ready, None).unwrap();
    let card = visible
        .items
        .iter()
        .find(|card| card.id == target.id)
        .unwrap();
    assert_eq!(
        card.waiting_on
            .iter()
            .map(|task| task.id)
            .collect::<Vec<_>>(),
        [first.id, second.id]
    );
    let available = || {
        store
            .list_board_tasks(Status::Ready, None, &TaskFilters::default(), false)
            .unwrap()
            .items
            .iter()
            .any(|task| task.id == target.id)
    };
    assert!(!available());
    let claim = id();
    assert!(matches!(
        store.claim(target.id, "Codex", &claim),
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        store.advance_task(target.id, target.edit_revision, TaskAction::Start),
        Err(Error::Conflict(_))
    ));
    // Enforce the same rule for an SQLite writer already running older code.
    let legacy_writer = rusqlite::Connection::open(&path).unwrap();
    assert!(
        legacy_writer
            .execute(
                "UPDATE tasks SET status = 'in_progress' WHERE id = ?1",
                [target.id]
            )
            .is_err()
    );

    let started = store
        .advance_task(first.id, first.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(first.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    archive_current(&store, first.id).unwrap();
    assert_eq!(
        store
            .detail(first.id, None)
            .unwrap()
            .relations
            .parent
            .unwrap()
            .id,
        parent.id
    );
    assert!(matches!(
        create_child("Archived parent", first.id),
        Err(Error::Conflict(_))
    ));
    assert!(!available());

    let second_claim = id();
    store.claim(second.id, "Codex", &second_claim).unwrap();
    let review = store
        .verify(second.id, &second_claim, &id(), verify(true, true))
        .unwrap();
    assert_eq!(review.status, Status::InReview);
    assert!(!available());
    assert!(matches!(
        store.claim(target.id, "Codex", &claim),
        Err(Error::Conflict(_))
    ));
    store
        .review(
            second.id,
            review.latest_verification_id.unwrap(),
            Decision::Approve,
            "",
        )
        .unwrap();
    assert!(available());
    assert_eq!(
        store.claim(target.id, "Codex", &claim).unwrap().status,
        Status::InProgress
    );
    assert!(matches!(
        store.update_dependency(target.id, parent.id, add),
        Err(Error::Conflict(_))
    ));
}
