use super::*;

#[test]
fn batch_tasks_are_atomic_and_only_record_real_changes() {
    use signoff_board::{BatchAction, BatchTasks, Task, TaskVersion};

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("batch.sqlite3")).unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Batch".into(),
            ..Default::default()
        })
        .unwrap();
    let a = store.create("A", "", vec!["test".into()]).unwrap();
    let b = store.create("B", "", vec!["test".into()]).unwrap();
    let read = |task: &Task| store.detail(task.id, None).unwrap().task;
    let history = |task: &Task| {
        store
            .edit_history(EditTarget::Task(task.id), None)
            .unwrap()
            .items
    };
    let run = |tasks: &[&Task], action| {
        store.batch_tasks(BatchTasks {
            tasks: tasks
                .iter()
                .map(|task| TaskVersion {
                    task_id: task.id,
                    expected_revision: task.edit_revision,
                })
                .collect(),
            action,
        })
    };
    let high = || BatchAction::SetPriority {
        priority: Priority::High,
    };
    let assign = || BatchAction::SetProject {
        project_id: project.id,
    };
    assert!(run(&[], high()).is_err());
    assert!(run(&[&a, &a], high()).is_err());
    assert!(run(&[&a, &b], BatchAction::SetProject { project_id: -1 }).is_err());
    assert_eq!(run(&[&a], high()).unwrap().changed, 1);
    assert!(run(&[&b, &a], assign()).is_err());
    assert!(read(&b).project.is_none());
    assert!(history(&b).is_empty());
    let a = read(&a);
    assert_eq!(run(&[&a, &b], high()).unwrap().changed, 1);
    assert_eq!(read(&a).edit_revision, a.edit_revision);
    assert_eq!(history(&a).len(), 1);
    let b = read(&b);
    assert_eq!(b.priority, Priority::High);
    assert_eq!(run(&[&a, &b], assign()).unwrap().changed, 2);
    let (a, b) = (read(&a), read(&b));
    assert_eq!(a.project.as_ref().unwrap().id, project.id);
    assert_eq!(
        history(&b)[0].changes[0].after,
        format!("#{} Batch", project.id)
    );
    assert_eq!(
        run(&[&a, &b], BatchAction::RemoveProject).unwrap().changed,
        2
    );
    assert!(read(&b).project.is_none());
    let complete = |task: &Task| {
        let started = store
            .advance_task(task.id, read(task).edit_revision, TaskAction::Start)
            .unwrap();
        store
            .advance_task(task.id, started.edit_revision, TaskAction::Complete)
            .unwrap()
    };
    let a = complete(&a);
    assert!(run(&[&a, &read(&b)], BatchAction::Archive).is_err());
    assert!(read(&a).archived_at.is_none());
    assert_eq!(read(&a).edit_revision, a.edit_revision);
    let b = complete(&b);
    assert_eq!(run(&[&a, &b], BatchAction::Archive).unwrap().changed, 2);
    assert!(read(&a).archived_at.is_some() && read(&b).archived_at.is_some());
    assert!(run(&[&read(&a)], assign()).is_err());
}

#[test]
fn source_import_preserves_origin_and_never_duplicates_an_identical_retry() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sources.sqlite3");
    let store = Store::open(&path).unwrap();
    let draft = TaskDraft {
        title: "Review the imported work".into(),
        description: "**Original notes.**".into(),
        criteria: vec!["One".into(), "Two".into()],
    };
    let context = TaskContext {
        pr_url: Some("https://github.com/team/repo/pull/9".into()),
        ..TaskContext::default()
    };
    let request = id();
    let source_url =
        "https://github.com/team/repo/issues/12?utm_source=notification#issuecomment-1";
    let imported = store
        .create_from_source(draft.clone(), None, context.clone(), source_url, &request)
        .unwrap();
    assert_eq!(
        imported.source.as_ref().unwrap().kind,
        SourceKind::GithubIssue
    );
    assert_eq!(
        imported.source.as_ref().unwrap().url,
        "https://github.com/team/repo/issues/12"
    );
    let detail = store.detail(imported.id, None).unwrap();
    assert_eq!(detail.events.items.len(), 1);
    assert_eq!(detail.events.items[0].actor, "Agent");
    assert!(detail.events.items[0].verification.is_none());

    let updated = TaskDraft {
        title: "Edited title".into(),
        ..draft.clone()
    };
    store
        .edit_task(
            imported.id,
            0,
            Some(updated.clone()),
            None,
            TaskContext::default(),
            Default::default(),
        )
        .unwrap();
    let replay = store
        .create_from_source(
            draft.clone(),
            None,
            context.clone(),
            "https://github.com/team/repo/issues/12",
            &request,
        )
        .unwrap();
    assert_eq!(
        (replay.id, replay.title),
        (imported.id, updated.title.clone())
    );
    assert_eq!(replay.source, imported.source);
    assert!(matches!(
        store.create_from_source(updated, None, context, source_url, &request),
        Err(Error::Conflict(_))
    ));

    let pull = store
        .create_task(
            draft.clone(),
            None,
            TaskContext::default(),
            Some("https://github.com/team/repo/pull/42/files"),
            Default::default(),
            Default::default(),
        )
        .unwrap();
    assert_eq!(
        pull.source.as_ref().unwrap().kind,
        SourceKind::GithubPullRequest
    );
    assert_eq!(
        pull.source.unwrap().url,
        "https://github.com/team/repo/pull/42"
    );
    let chat_url = format!("codex://threads/{}", id());
    let chat = store
        .create_task(
            draft.clone(),
            None,
            TaskContext::default(),
            Some(&chat_url),
            Default::default(),
            Default::default(),
        )
        .unwrap();
    assert_eq!(chat.source.as_ref().unwrap().kind, SourceKind::CodexChat);
    assert_eq!(chat.source.unwrap().url, chat_url);
    assert!(
        store
            .create_task(
                draft.clone(),
                None,
                TaskContext::default(),
                Some("https://github.com.evil.test/team/repo/issues/12"),
                Default::default(),
                Default::default()
            )
            .is_err()
    );
    assert!(
        store
            .create_task(
                draft,
                None,
                TaskContext::default(),
                Some("codex://threads/invalid"),
                Default::default(),
                Default::default()
            )
            .is_err()
    );
    let reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.list(Status::Ready, None).unwrap().items.len(), 3);
    assert_eq!(
        reopened.detail(imported.id, None).unwrap().task.source,
        imported.source
    );
}

#[test]
fn only_one_concurrent_claim_wins() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("board.sqlite3")).unwrap();
    let task = store
        .create("Claim once", "", vec!["A criterion".into()])
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let workers: Vec<_> = ["One", "Two"]
        .into_iter()
        .map(|agent| {
            let store = store.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let claim = id();
                barrier.wait();
                store.claim(task.id, agent, &claim)
            })
        })
        .collect();
    let results = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, Err(Error::Conflict(_))))
            .count(),
        1
    );
}

#[test]
fn cancel_checks_latest_work_and_keeps_the_prerequisite_blocked() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("cancel.sqlite3")).unwrap();
    let task = store
        .create("Fix", "", vec!["A".into(), "B".into()])
        .unwrap();
    let next = store.create("Ship", "", vec!["Test".into()]).unwrap();
    store
        .update_dependency(next.id, task.id, DependencyAction::Add)
        .unwrap();
    let cancel = |reason: &str, expected_event_id| {
        store.advance_task(
            task.id,
            task.edit_revision,
            TaskAction::Cancel {
                reason: reason.into(),
                expected_event_id,
            },
        )
    };
    let last = || {
        store
            .detail(task.id, None)
            .unwrap()
            .events
            .items
            .first()
            .map(|event| event.id)
    };
    let initial = last();
    assert!(cancel("  ", initial).is_err());
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    assert!(cancel("Stale", initial).is_err());
    let claimed = last();
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    assert!(cancel("Stale", claimed).is_err());
    let canceled = cancel("Replaced by **B**", last()).unwrap();
    assert_eq!(canceled.status, Status::Canceled);
    assert!(canceled.archived_at.is_some() && canceled.agent.is_none());
    let graph = store.task_graph(next.id).unwrap();
    assert_eq!(graph.critical[0].task_id, canceled.id);
    assert!(graph.tasks[1].blocked);
    assert!(
        store
            .progress(task.id, &claim, &id(), "late update")
            .is_err()
    );
    assert!(
        store
            .review(
                task.id,
                submitted.latest_verification_id.unwrap(),
                Decision::Approve,
                ""
            )
            .is_err()
    );
    assert!(
        store
            .unarchive_task(task.id, canceled.edit_revision)
            .is_err()
    );
    assert!(store.claim(next.id, "Codex", &id()).is_err());
    assert_eq!(
        store
            .list_archived(None, &TaskFilters::default())
            .unwrap()
            .items[0]
            .id,
        task.id
    );
    assert_eq!(store.list(Status::Canceled, None).unwrap().items.len(), 1);
    assert!(store.list(Status::Done, None).unwrap().items.is_empty());
    let detail = store.detail(task.id, None).unwrap();
    assert_eq!(detail.events.items[0].note, "Replaced by **B**");
    assert_eq!(detail.events.items[0].kind, "canceled");
    assert_eq!(
        detail.latest_verification.unwrap().id,
        submitted.latest_verification_id.unwrap()
    );
    store
        .update_dependency(next.id, task.id, DependencyAction::Remove)
        .unwrap();
    assert!(
        store
            .update_dependency(next.id, task.id, DependencyAction::Add)
            .is_err()
    );
    store.claim(next.id, "Codex", &id()).unwrap();
}

#[test]
fn reopening_ordinary_work_keeps_signoff_history_without_reviving_the_claim() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("reopen.sqlite3")).unwrap();
    let task = store
        .create("Fix", "", vec!["A".into(), "B".into()])
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    let verification = submitted.latest_verification_id.unwrap();
    let done = store
        .review(task.id, verification, Decision::Approve, "OK")
        .unwrap();
    let reopen = || store.advance_task(task.id, done.edit_revision, TaskAction::Reopen);
    let reopened = reopen().unwrap();
    assert_eq!(reopened.status, Status::Planned);
    assert!(reopened.agent.is_none());
    assert!(reopen().is_err());
    assert!(store.progress(task.id, &claim, &id(), "Late").is_err());
    let detail = store.detail(task.id, None).unwrap();
    assert_eq!(detail.latest_verification.unwrap().id, verification);
    assert_eq!(detail.events.items[0].kind, "reopened");
    assert_eq!(detail.events.items[1].note, "OK");
    let started = store
        .advance_task(task.id, reopened.edit_revision, TaskAction::Start)
        .unwrap();
    let completed = store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    assert_eq!(
        store
            .advance_task(task.id, completed.edit_revision, TaskAction::Reopen)
            .unwrap()
            .status,
        Status::Planned
    );
}
