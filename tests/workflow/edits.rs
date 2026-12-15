use super::*;

#[test]
fn card_edits_preserve_the_plan_reject_stale_changes_and_protect_finished_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("card.sqlite3")).unwrap();
    let task = store.create("Work", "Brief", vec!["Test".into()]).unwrap();
    let planned = store
        .set_today_plan(task.id, task.edit_revision, "2028-02-29", true)
        .unwrap();
    let edit = |rev, json: &str| {
        store.edit_task_card(
            task.id,
            rev,
            serde_json::from_str::<CardChanges>(json).unwrap(),
        )
    };
    assert!(edit(planned.edit_revision, "{}").is_err());
    assert!(
        edit(
            planned.edit_revision,
            r#"{"priority":"high","due_date":"2028-02-30"}"#
        )
        .is_err()
    );
    let updated = edit(
        planned.edit_revision,
        r#"{"priority":"high","due_date":"2028-03-01"}"#,
    )
    .unwrap();
    assert_eq!(updated.priority, Priority::High);
    assert!(matches!(
        edit(planned.edit_revision, r#"{"due_date":null}"#),
        Err(Error::Conflict(_))
    ));
    let low = edit(updated.edit_revision, r#"{"priority":"low"}"#).unwrap();
    assert_eq!(low.due_date.as_deref(), Some("2028-03-01"));
    let cleared = edit(low.edit_revision, r#"{"due_date":null}"#).unwrap();
    assert!(cleared.due_date.is_none());
    assert_eq!(cleared.planned_date, planned.planned_date);
    assert_eq!(cleared.priority, Priority::Low);
    assert_eq!(cleared.description, task.description);
    let started = store
        .advance_task(task.id, cleared.edit_revision, TaskAction::Start)
        .unwrap();
    let done = store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    assert!(matches!(
        edit(done.edit_revision, r#"{"priority":"high"}"#),
        Err(Error::Conflict(_))
    ));
    let archived = archive_current(&store, task.id).unwrap();
    assert!(matches!(
        edit(archived.edit_revision, r#"{"priority":"high"}"#),
        Err(Error::Conflict(_))
    ));
}

#[test]
fn edits_during_claim_require_fresh_ack_and_reviews_keep_their_original_brief() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("edits.sqlite3")).unwrap();
    let task = store
        .create("Old", "Old description", vec!["A".into(), "B".into()])
        .unwrap();
    let edit = |revision, title: &str, first: &str| {
        store.edit_task(
            task.id,
            revision,
            Some(TaskDraft {
                title: title.into(),
                description: format!("About {title}"),
                criteria: vec![first.into(), "B".into()],
            }),
            None,
            TaskContext::default(),
            Default::default(),
        )
    };
    let read = || store.detail(task.id, None).unwrap();
    let claim = id();
    store.claim(task.id, "Agent", &claim).unwrap();
    let retry = id();
    store
        .verify(task.id, &claim, &retry, verify(false, true))
        .unwrap();
    let changed = edit(task.edit_revision, "Revised", "A").unwrap();
    assert_eq!(changed.agent.as_deref(), Some("Agent"));
    assert_eq!(changed.status, Status::InProgress);
    let old = read().requirements_change.unwrap().id;
    assert!(edit(task.edit_revision, "Stale", "A").is_err());
    let changed = edit(changed.edit_revision, "Revised", "C").unwrap();
    store
        .progress(task.id, &claim, &id(), "Rechecking")
        .unwrap();
    let latest = read().requirements_change.unwrap().id;
    assert!(latest > old);
    store
        .verify(task.id, &claim, &retry, verify(false, true))
        .unwrap();
    let request = id();
    for stale in [None, Some(old)] {
        assert!(matches!(
            store.verify_current(task.id, &claim, &request, verify(true, true), stale),
            Err(Error::Conflict(_))
        ));
    }
    let review = store
        .verify_current(task.id, &claim, &request, verify(true, true), Some(latest))
        .unwrap();
    let evidence = review.latest_verification_id.unwrap();
    assert_eq!(review.status, Status::InReview);
    let corrected = edit(changed.edit_revision, "Typo fix", "C").unwrap();
    assert_eq!(corrected.status, Status::InReview);
    let returned = edit(corrected.edit_revision, "New scope", "D").unwrap();
    assert_eq!(returned.status, Status::Ready);
    assert!(returned.agent.is_none());
    assert!(
        store
            .review(task.id, evidence, Decision::Approve, "")
            .is_err()
    );
    let detail = read();
    assert!(detail.latest_return.is_some());
    let snapshot = detail.latest_verification.unwrap();
    assert_eq!(snapshot.verification_criteria.unwrap(), ["C", "B"]);
    assert_eq!(
        snapshot.verification_brief.unwrap().description,
        "About Revised"
    );
    let next = id();
    store.claim(task.id, "Agent", &next).unwrap();
    assert!(read().requirements_change.is_none());
    let review = store
        .verify(task.id, &next, &id(), verify(true, true))
        .unwrap();
    let done = store
        .review(
            task.id,
            review.latest_verification_id.unwrap(),
            Decision::Approve,
            "",
        )
        .unwrap();
    let edited = edit(done.edit_revision, "Completed", "E").unwrap();
    assert_eq!(edited.status, Status::Done);
    assert_eq!(
        read()
            .latest_verification
            .unwrap()
            .verification_brief
            .unwrap()
            .title,
        "New scope"
    );
    let archived = archive_current(&store, task.id).unwrap();
    assert!(edit(archived.edit_revision, "Archived", "X").is_err());
    let history = store.edit_history(EditTarget::Task(task.id), None).unwrap();
    assert_eq!(history.items.len(), 5);
    assert_eq!(history.items[0].actor, "Human");
    assert_eq!(history.items[0].changes[0].before, "New scope");
    assert_eq!(history.items[0].changes[0].after, "Completed");
}

#[test]
fn quick_edits_page_without_triggering_a_requirements_change() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("pages.sqlite3")).unwrap();
    let mut task = store.create("Edit", "", vec!["A".into()]).unwrap();
    store.claim(task.id, "Agent", &id()).unwrap();
    for i in 0..11 {
        task = store
            .set_today_plan(task.id, task.edit_revision, "2026-12-12", i % 2 == 0)
            .unwrap();
    }
    task = store
        .edit_task_card(
            task.id,
            task.edit_revision,
            CardChanges {
                priority: Some(Priority::High),
                due_date: None,
            },
        )
        .unwrap();
    assert!(
        store
            .detail(task.id, None)
            .unwrap()
            .requirements_change
            .is_none()
    );
    let target = EditTarget::Task(task.id);
    let first = store.edit_history(target, None).unwrap();
    assert_eq!(first.items.len(), 10);
    assert_eq!(first.items[0].changes[0].after, "high");
    let second = store.edit_history(target, first.next_before_id).unwrap();
    assert_eq!(second.items.len(), 2);
    assert!(second.items[0].id < first.items.last().unwrap().id);
    assert!(second.next_before_id.is_none());
}

#[test]
fn task_tags_validate_and_record_only_real_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tags.sqlite3");
    let store = Store::open(&path).unwrap();
    let task = store
        .create("Tagged task", "", vec!["test".into()])
        .unwrap();
    assert!(store.detail(task.id, None).unwrap().task.tags.is_empty());
    let edit = |expected_revision, tags| {
        store.edit_task(
            task.id,
            expected_revision,
            None,
            None,
            TaskContext::default(),
            TaskEditOptions {
                tags,
                ..Default::default()
            },
        )
    };
    for invalid in [
        vec![" ".into()],
        vec!["two，tags".into()],
        vec!["a\nb".into()],
        vec!["猫".repeat(33)],
        (0..21).map(|n| n.to_string()).collect(),
    ] {
        assert!(matches!(
            edit(task.edit_revision, Some(invalid)),
            Err(Error::Invalid(_))
        ));
    }
    let tagged = edit(
        task.edit_revision,
        Some(vec![
            " 前端 ".into(),
            "UI".into(),
            "ui".into(),
            "前端".into(),
        ]),
    )
    .unwrap();
    assert_eq!(tagged.tags, ["UI", "前端"]);
    assert!(matches!(
        edit(task.edit_revision, Some(vec![])),
        Err(Error::Conflict(_))
    ));
    let retained = edit(tagged.edit_revision, None).unwrap();
    assert_eq!(retained.tags, tagged.tags);
    let reopened = Store::open(&path).unwrap();
    assert_eq!(
        reopened.detail(task.id, None).unwrap().task.tags,
        tagged.tags
    );
    let cleared = edit(retained.edit_revision, Some(vec![])).unwrap();
    assert!(cleared.tags.is_empty());
    assert!(
        store
            .board_snapshot(
                None,
                &TaskFilters::default(),
                &HashMap::new(),
                BoardScope::Board
            )
            .unwrap()
            .tags
            .is_empty()
    );
    let history = store
        .edit_history(EditTarget::Task(task.id), None)
        .unwrap()
        .items;
    assert_eq!(history.len(), 2);
    assert!(matches!(
        history[0].changes[0].field,
        signoff_board::Field::Tags
    ));
    assert_eq!(history[0].changes[0].before, "UI, 前端");
    assert_eq!(history[0].changes[0].after, "");
}

#[test]
fn tag_edits_keep_agent_claim_and_review_intact() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tag-review.sqlite3")).unwrap();
    let task = store
        .create("Review", "", vec!["first".into(), "second".into()])
        .unwrap();
    let claim = id();
    let claimed = store.claim(task.id, "Codex", &claim).unwrap();
    let change = |revision, name: &str| {
        store
            .edit_task(
                task.id,
                revision,
                None,
                None,
                TaskContext::default(),
                TaskEditOptions {
                    tags: Some(vec![name.into()]),
                    ..Default::default()
                },
            )
            .unwrap()
    };
    let tagged = change(claimed.edit_revision, "开发");
    assert_eq!(tagged.agent.as_deref(), Some("Codex"));
    assert!(
        store
            .detail(task.id, None)
            .unwrap()
            .requirements_change
            .is_none()
    );
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    let waiting = change(submitted.edit_revision, "验收");
    assert_eq!(waiting.status, Status::InReview);
    assert_eq!(
        waiting.latest_verification_id,
        submitted.latest_verification_id
    );
    assert_eq!(waiting.tags, ["验收"]);
}
