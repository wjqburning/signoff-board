use super::*;

#[test]
fn planning_and_personal_tasks_keep_agent_signoff_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("board.sqlite3")).unwrap();
    let task = store
        .create_task(
            TaskDraft {
                title: "Personal task".into(),
                description: String::new(),
                criteria: vec![],
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement {
                status: InitialStatus::Planned,
                priority: Priority::High,
                ..TaskPlacement::default()
            },
            Default::default(),
        )
        .unwrap();
    assert_eq!(task.status, Status::Planned);
    assert_eq!(task.priority, Priority::High);
    assert!(store.list(Status::Ready, None).unwrap().items.is_empty());
    assert!(matches!(
        store.claim(task.id, "Codex", &id()),
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        store.advance_task(task.id, task.edit_revision, TaskAction::MarkReady),
        Err(Error::Conflict(_))
    ));
    let started = store
        .advance_task(task.id, task.edit_revision, TaskAction::Start)
        .unwrap();
    assert_eq!(started.status, Status::InProgress);
    assert_eq!(started.agent, None);
    assert!(matches!(
        store.advance_task(task.id, task.edit_revision, TaskAction::Complete),
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        store.verify(task.id, &id(), &id(), verify(true, true)),
        Err(Error::Conflict(_))
    ));
    let completed = store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    assert_eq!(completed.status, Status::Done);
    assert_eq!(completed.latest_verification_id, None);
    assert!(matches!(
        store.advance_task(task.id, started.edit_revision, TaskAction::Complete),
        Err(Error::Conflict(_))
    ));
    archive_current(&store, task.id).unwrap();
    let detail = store.detail(task.id, None).unwrap();
    assert_eq!(
        detail
            .events
            .items
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>(),
        ["manual_completed", "manual_started", "created"]
    );

    let ready = store
        .create("Agent task", "", vec!["Build".into(), "Test".into()])
        .unwrap();
    let planned = store
        .advance_task(ready.id, ready.edit_revision, TaskAction::Plan)
        .unwrap();
    let ready = store
        .advance_task(ready.id, planned.edit_revision, TaskAction::MarkReady)
        .unwrap();
    assert_eq!(ready.status, Status::Ready);
    let claim = id();
    let claimed = store.claim(ready.id, "Codex", &claim).unwrap();
    assert!(matches!(
        store.advance_task(ready.id, claimed.edit_revision, TaskAction::Complete),
        Err(Error::Conflict(_))
    ));
    let pending = store
        .verify(ready.id, &claim, &id(), verify(true, true))
        .unwrap();
    assert_eq!(pending.status, Status::InReview);
    assert!(matches!(
        store.advance_task(ready.id, pending.edit_revision, TaskAction::Complete),
        Err(Error::Conflict(_))
    ));
    assert_eq!(
        store
            .review(
                ready.id,
                pending.latest_verification_id.unwrap(),
                Decision::Approve,
                ""
            )
            .unwrap()
            .status,
        Status::Done
    );
}

#[test]
fn templates_and_repeat_rules_survive_restart_and_month_ends() {
    use signoff_board::{Cadence, PlanningAction::Repeat, Recurrence, TemplateAction};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repeat.sqlite3");
    let store = Store::open(&path).unwrap();
    let template = || TemplateAction::Save {
        draft: TaskDraft {
            title: "release".into(),
            description: "**Plan**".into(),
            criteria: vec!["check".into()],
        },
    };
    let saved = store.templates(template()).unwrap().items[0].id;
    assert!(store.templates(template()).is_err());
    let mut ids = Vec::new();
    for cadence in [Cadence::Daily, Cadence::Weekly, Cadence::Monthly] {
        let task = store
            .create("seed", "**Plan**", vec!["check".into()])
            .unwrap();
        store
            .plan(Repeat {
                task_id: task.id,
                expected_revision: task.edit_revision,
                rule: Some(Recurrence {
                    cadence,
                    next_on: "2096-01-31".into(),
                }),
            })
            .unwrap();
        ids.push(task.id);
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(
        store.templates(TemplateAction::List).unwrap().items[0]
            .draft
            .criteria,
        ["check"]
    );
    assert!(
        store
            .templates(TemplateAction::Delete { id: saved })
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(store.generate_due("2096-01-30").unwrap(), 0);
    assert_eq!(store.generate_due("2096-01-31").unwrap(), 3);
    assert_eq!(store.generate_due("2096-01-31").unwrap(), 0);
    for (task_id, next) in ids
        .iter()
        .copied()
        .zip(["2096-02-01", "2096-02-07", "2096-02-29"])
    {
        let detail = store.detail(task_id, None).unwrap();
        assert_eq!(detail.recurrence.unwrap().next_on, next);
        if task_id != ids[2] {
            store
                .plan(Repeat {
                    task_id,
                    expected_revision: detail.task.edit_revision,
                    rule: None,
                })
                .unwrap();
        }
    }
    assert_eq!(store.generate_due("2096-03-31").unwrap(), 2);
    assert_eq!(
        store
            .detail(ids[2], None)
            .unwrap()
            .recurrence
            .unwrap()
            .next_on,
        "2096-04-30"
    );
    let copies = store.list(Status::Planned, None).unwrap();
    assert_eq!(copies.items.len(), 5);
    assert_eq!(copies.items[0].planned_date.as_deref(), Some("2096-03-31"));
    assert!(copies.items.iter().all(|t| t.due_date.is_none()));
}

#[test]
fn subtask_proposals_require_a_human_and_create_edges_atomically() {
    use signoff_board::{PlanningAction, ProposalInput, ProposedTask};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("proposals.sqlite3")).unwrap();
    let parent = store.create("parent", "", vec!["ok".into()]).unwrap();
    let child = |title: &str, depends_on| ProposedTask {
        draft: TaskDraft {
            title: title.into(),
            description: String::new(),
            criteria: vec![],
        },
        depends_on,
    };
    let input = |request_id, dep| ProposalInput {
        request_id,
        task_id: parent.id,
        agent: "Codex".into(),
        children: vec![child("one", vec![]), child("two", vec![dep])],
    };
    assert!(store.propose_subtasks(input(id(), 2)).is_err());
    let request = id();
    let proposal_id = store.propose_subtasks(input(request.clone(), 1)).unwrap();
    assert_eq!(
        proposal_id,
        store.propose_subtasks(input(request, 1)).unwrap()
    );
    let detail = store.detail(parent.id, None).unwrap();
    assert_eq!(detail.proposal.unwrap().id, proposal_id);
    assert!(detail.relations.children.is_empty());
    let decide = |proposal_id, accept| PlanningAction::Decide {
        task_id: parent.id,
        expected_revision: parent.edit_revision,
        proposal_id,
        accept,
    };
    store.plan(decide(proposal_id, false)).unwrap();
    assert!(
        store
            .detail(parent.id, None)
            .unwrap()
            .relations
            .children
            .is_empty()
    );
    let second = store.propose_subtasks(input(id(), 1)).unwrap();
    store.plan(decide(second, true)).unwrap();
    assert!(store.plan(decide(second, true)).is_err());
    let detail = store.detail(parent.id, None).unwrap();
    assert!(detail.proposal.is_none());
    assert_eq!(detail.relations.children.len(), 2);
    let two = detail
        .relations
        .children
        .iter()
        .find(|item| item.title == "two")
        .unwrap();
    let child = store.detail(two.id, None).unwrap();
    assert_eq!(child.relations.prerequisites[0].title, "one");
    assert!(
        store
            .plan(PlanningAction::Move {
                task_id: two.id,
                expected_revision: child.task.edit_revision,
                target: Status::InProgress,
                before_id: None
            })
            .is_err()
    );
}

#[test]
fn task_batch_rolls_back_retries_and_unblocks_after_all_prerequisites() {
    use signoff_board::{PlanningAction, ProposedTask, TaskBatchInput};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("batch.sqlite3");
    let store = Store::open(&path).unwrap();
    let request_id = id();
    let input = || TaskBatchInput {
        agent: "Test".into(),
        project_id: None,
        request_id: request_id.clone(),
        tasks: [
            ("Ship", vec![2, 3]),
            ("Server", vec![4]),
            ("Client", vec![]),
            ("DB", vec![]),
        ]
        .into_iter()
        .map(|(title, depends_on)| ProposedTask {
            draft: TaskDraft {
                title: title.into(),
                description: String::new(),
                criteria: vec!["Check".into()],
            },
            depends_on,
        })
        .collect(),
    };
    let proposal_id = store.propose_task_batch(input()).unwrap();
    let decide = || PlanningAction::DecideBatch {
        proposal_id,
        request_id: request_id.clone(),
        accept: true,
    };
    let db = rusqlite::Connection::open(path).unwrap();
    // Inject failure after task creation and before the receipt is written.
    db.execute_batch(
        "CREATE TRIGGER abort_edge BEFORE INSERT ON task_dependencies
        BEGIN SELECT RAISE(ABORT, 'test rollback'); END;",
    )
    .unwrap();
    assert!(store.plan(decide()).is_err());
    for table in ["tasks", "task_events", "task_dependencies"] {
        assert!(
            !db.prepare(&format!("SELECT 1 FROM {table}"))
                .unwrap()
                .exists([])
                .unwrap()
        );
    }
    assert_eq!(store.task_batch(proposal_id).unwrap().decision, None);
    db.execute_batch("DROP TRIGGER abort_edge").unwrap();

    let barrier = Barrier::new(2);
    std::thread::scope(|s| {
        let submit = || {
            barrier.wait();
            store.plan(decide())
        };
        let other = s.spawn(submit);
        assert_ne!(submit().is_ok(), other.join().unwrap().is_ok());
    });
    assert_eq!(store.propose_task_batch(input()).unwrap(), proposal_id);
    let result = store.task_batch(proposal_id).unwrap();
    assert_eq!(result.stages, vec![vec![3, 4], vec![2], vec![1]]);
    let ids = result.task_ids.unwrap();
    assert_eq!(ids.len(), 4);
    assert_eq!(
        db.query_row("SELECT count(*) FROM tasks", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
    let finish = |task| {
        let started = store.advance_task(task, 0, TaskAction::Start).unwrap();
        store
            .advance_task(task, started.edit_revision, TaskAction::Complete)
            .unwrap();
    };
    assert!(store.claim(ids[1], "Tester", &id()).is_err());
    finish(ids[3]);
    finish(ids[1]);
    assert!(store.claim(ids[0], "Tester", &id()).is_err());
    finish(ids[2]);
    store.claim(ids[0], "Tester", &id()).unwrap();

    // SQLite enforces the array length, but a damaged receipt can still repeat an ID.
    db.execute(
        "UPDATE task_batch_proposals SET task_ids='[1,2,2,4]' WHERE id=?",
        [proposal_id],
    )
    .unwrap();
    assert!(matches!(
        store.task_batch(proposal_id),
        Err(signoff_board::Error::Conflict(
            "Invalid task batch receipt."
        ))
    ));
}
