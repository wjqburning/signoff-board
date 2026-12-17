use super::*;

#[test]
fn both_rounds_preserve_evidence_and_only_human_approval_finishes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("board.sqlite3");
    let desktop = Store::open(&path).unwrap();
    let mcp = Store::open(&path).unwrap();
    let task = desktop
        .create(
            "Preview",
            "",
            vec!["Tests pass".into(), "Preview opens".into()],
        )
        .unwrap();
    let task_id = task.id;
    let claim = id();
    mcp.claim(task_id, "Codex", &claim).unwrap();

    let progress = id();
    for _ in 0..2 {
        mcp.progress(task_id, &claim, &progress, "Started the preview tests")
            .unwrap();
    }
    assert!(matches!(
        mcp.progress(task_id, &claim, &progress, "Different note"),
        Err(Error::Conflict(_))
    ));

    let mut incomplete = verify(true, true);
    incomplete.checks.pop();
    assert!(matches!(
        mcp.verify(task_id, &claim, &id(), incomplete),
        Err(Error::Invalid(_))
    ));

    let failed = mcp
        .verify(task_id, &claim, &id(), verify(true, false))
        .unwrap();
    assert_eq!(failed.status, Status::InProgress);
    assert!(
        desktop
            .review(
                task_id,
                failed.latest_verification_id.unwrap(),
                Decision::Approve,
                ""
            )
            .is_err()
    );
    let successful_request = id();
    let passed = mcp
        .verify(task_id, &claim, &successful_request, verify(true, true))
        .unwrap();
    assert_eq!(
        mcp.verify(task_id, &claim, &successful_request, verify(true, true))
            .unwrap()
            .status,
        Status::InReview
    );
    assert_eq!(passed.status, Status::InReview);
    let first_review = passed.latest_verification_id.unwrap();

    assert!(matches!(
        desktop.review(task_id, first_review, Decision::Return, ""),
        Err(Error::Invalid(_))
    ));
    desktop
        .review(
            task_id,
            first_review,
            Decision::Return,
            "Check the dark theme.",
        )
        .unwrap();
    assert_eq!(
        desktop.detail(task_id, None).unwrap().task.status,
        Status::Ready
    );
    assert!(
        mcp.progress(task_id, &claim, &id(), "Stale session")
            .is_err()
    );
    let next_claim = id();
    mcp.claim(task_id, "Codex", &next_claim).unwrap();
    let next = mcp
        .verify(task_id, &next_claim, &id(), verify(true, true))
        .unwrap();
    assert!(
        desktop
            .review(task_id, first_review, Decision::Approve, "")
            .is_err()
    );
    desktop
        .review(
            task_id,
            next.latest_verification_id.unwrap(),
            Decision::Approve,
            "Accepted.",
        )
        .unwrap();

    let saved = Store::open(&path).unwrap().detail(task_id, None).unwrap();
    assert_eq!(saved.task.status, Status::Done);
    assert_eq!(
        saved
            .events
            .items
            .iter()
            .filter(|event| event.kind == "progress")
            .count(),
        1
    );
    assert_eq!(
        saved
            .events
            .items
            .iter()
            .filter(|event| event.verification.is_some())
            .count(),
        3
    );
    assert!(
        saved
            .events
            .items
            .iter()
            .any(|event| event.note == "Check the dark theme.")
    );
}

#[test]
fn drag_keeps_priority_and_paging_and_cannot_bypass_review() {
    use signoff_board::PlanningAction::Move;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("move.sqlite3")).unwrap();
    let mut tasks = Vec::new();
    for i in 0..53 {
        tasks.push(
            store
                .create(&format!("item {i}"), "", vec!["check".into()])
                .unwrap()
                .id,
        );
    }
    let first = tasks[0];
    let last = tasks[52];
    let action = |task_id, expected_revision, target, before_id| Move {
        task_id,
        expected_revision,
        target,
        before_id,
    };
    store
        .plan(action(first, 0, Status::Ready, Some(last)))
        .unwrap();
    let page = store.list(Status::Ready, None).unwrap();
    assert_eq!(page.items[0].id, first);
    let rest = store.list(Status::Ready, page.next_before_id).unwrap();
    let all: Vec<_> = page.items.iter().chain(&rest.items).map(|t| t.id).collect();
    tasks[1..].reverse();
    assert_eq!(all, tasks);
    assert!(store.plan(action(first, 0, Status::Planned, None)).is_err());
    assert!(
        store
            .plan(action(first, 1, Status::InReview, None))
            .is_err()
    );
    assert!(
        store
            .plan(action(first, 1, Status::InProgress, Some(last)))
            .is_err()
    );
    assert_eq!(
        store.detail(first, None).unwrap().task.status,
        Status::Ready
    );
    store
        .plan(action(first, 1, Status::InProgress, None))
        .unwrap();
    store.plan(action(first, 2, Status::Done, None)).unwrap();
    let agent = store.claim(last, "Agent", &id()).unwrap();
    assert!(
        store
            .plan(action(last, agent.edit_revision, Status::Done, None))
            .is_err()
    );
    assert_eq!(
        store.detail(last, None).unwrap().task.status,
        Status::InProgress
    );
}

#[test]
fn change_summary_is_saved_with_the_verification_round() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("changes.sqlite3")).unwrap();
    let task = store
        .create("changes", "", vec!["a".into(), "b".into()])
        .unwrap();
    let claim = id();
    store.claim(task.id, "Agent", &claim).unwrap();
    let mut verification = verify(true, true);
    verification.files = vec!["src/lib.rs".into()];
    verification.commits = vec!["123abc".into()];
    verification.tests = vec!["cargo test passed".into()];
    let request = id();
    store
        .verify(task.id, &claim, &request, verification.clone())
        .unwrap();
    store
        .verify(task.id, &claim, &request, verification.clone())
        .unwrap();
    assert_eq!(
        store
            .detail(task.id, None)
            .unwrap()
            .latest_verification
            .unwrap()
            .verification
            .unwrap(),
        verification
    );
}

#[test]
fn review_comparison_keeps_returned_baseline_and_validates_each_reply() {
    use signoff_board::{EvidenceChange, FeedbackResponse};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("compare.sqlite3")).unwrap();
    let task = store
        .create("Retry", "", vec!["A".into(), "B".into()])
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let prior = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    let baseline = prior.latest_verification_id.unwrap();
    assert!(store.detail(task.id, None).unwrap().comparison.is_none());
    let returned = store
        .review(
            task.id,
            baseline,
            Decision::Return,
            "Retest **B**\n\nCheck A\nCheck logs",
        )
        .unwrap();
    let detail = store.detail(task.id, None).unwrap();
    assert_eq!(
        detail.return_items,
        ["Retest **B**", "Check A", "Check logs"]
    );
    let return_id = detail.latest_return.unwrap().id;
    store
        .edit_task(
            task.id,
            returned.edit_revision,
            Some(TaskDraft {
                title: "Retry".into(),
                description: "".into(),
                criteria: vec!["B".into(), "Updated A".into()],
            }),
            None,
            TaskContext::default(),
            Default::default(),
        )
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    store
        .verify(task.id, &claim, &id(), verify(false, true))
        .unwrap();
    let mut revision = verify(true, true);
    revision.responses.push(FeedbackResponse {
        item: 1,
        return_id,
        note: "**Retested** <script>bad()</script>".into(),
        criterion: Some(1),
        addressed: true,
    });
    for (change, value) in [("item", 4), ("criterion", 3), ("return_id", baseline)] {
        let mut invalid = serde_json::to_value(&revision).unwrap();
        invalid["responses"][0][change] = value.into();
        assert!(
            store
                .verify(
                    task.id,
                    &claim,
                    &id(),
                    serde_json::from_value(invalid).unwrap()
                )
                .is_err()
        );
    }
    let mut repeated = revision.clone();
    repeated.responses.push(revision.responses[0].clone());
    assert!(store.verify(task.id, &claim, &id(), repeated).is_err());
    let mut unsupported = verify(false, true);
    unsupported.responses = revision.responses.clone();
    assert!(store.verify(task.id, &claim, &id(), unsupported).is_err());
    revision.responses.push(FeedbackResponse {
        item: 2,
        return_id,
        note: "Still investigating".into(),
        criterion: None,
        addressed: false,
    });
    revision.tests.push("Retried twice".into());
    revision.references.push("report".into());
    let request = id();
    let pending = store
        .verify(task.id, &claim, &request, revision.clone())
        .unwrap();
    store.verify(task.id, &claim, &request, revision).unwrap();
    let detail = store.detail(task.id, None).unwrap();
    let delta = detail.comparison.unwrap();
    assert_eq!(delta.baseline_id, baseline);
    assert!(matches!(
        delta.criteria.as_slice(),
        [EvidenceChange::Changed, EvidenceChange::New]
    ));
    assert_eq!(delta.previous_evidence.len(), 1);
    assert_eq!(delta.previous_evidence[0].current_criteria, [1]);
    assert_eq!(
        delta.previous_evidence[0].evidence,
        "Inspected the saved output."
    );
    assert_eq!(delta.expired_criteria, ["A"]);
    assert_eq!(delta.added_tests, [1]);
    assert_eq!(delta.added_references, [2]);
    assert!(!detail.can_close_defect);
    assert!(
        store
            .review(
                task.id,
                pending.latest_verification_id.unwrap(),
                Decision::ApproveAndClose,
                ""
            )
            .is_err()
    );
    #[cfg(any(feature = "desktop", feature = "mcp"))]
    {
        let ui = signoff_board::board_ui::task_detail(&store, task.id, None, None, None).unwrap();
        let ui = serde_json::to_value(ui).unwrap();
        let latest = ui["latest_verification"]["id"].as_i64().unwrap();
        assert!(
            ui["event_order"]
                .as_array()
                .unwrap()
                .iter()
                .any(|id| *id == latest)
        );
        assert!(
            ui["events"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|event| event["id"] != latest)
        );
        assert!(
            ui["return_items"][0]
                .as_str()
                .unwrap()
                .contains("<strong>B</strong>")
        );
        let note = ui["latest_verification"]["verification"]["responses"][0]["note"]
            .as_str()
            .unwrap();
        assert!(note.contains("<strong>Retested</strong>") && !note.contains("<script>"));
    }
}

#[test]
fn review_combined_closure_is_explicit_current_and_atomic() {
    use signoff_board::DefectRetest;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("retest.sqlite3")).unwrap();
    let defect = store
        .create_defect(
            DefectDraft {
                title: "Bug".into(),
                description: "Evidence".into(),
                project_id: None,
                severity: None,
            },
            Default::default(),
        )
        .unwrap();
    let did = defect.summary.id;
    let task = store.convert_defect(did, defect.edit_revision).unwrap();
    let task = store
        .edit_task(
            task.id,
            task.edit_revision,
            Some(TaskDraft {
                title: "Fix".into(),
                description: "Evidence".into(),
                criteria: vec!["A".into(), "B".into()],
            }),
            None,
            TaskContext::default(),
            Default::default(),
        )
        .unwrap();
    store
        .advance_task(task.id, task.edit_revision, TaskAction::MarkReady)
        .unwrap();
    let retest = || DefectRetest {
        defect_id: did,
        expected_revision: store.get_defect(did).unwrap().edit_revision,
        criterion: 1,
    };
    let submit = |retest| {
        let claim = id();
        store.claim(task.id, "Codex", &claim).unwrap();
        let mut report = verify(true, true);
        report.defect_retest = retest;
        if report.defect_retest.is_some() {
            report.checks = vec![CriterionResult::Group {
                criteria: vec![1, 2],
                outcome: signoff_board::CheckOutcome::Passed,
                evidence: "Staging: repeated original steps, no crash.".into(),
            }];
            let mut wrong = report.clone();
            wrong.defect_retest.as_mut().unwrap().defect_id += 1;
            assert!(store.verify(task.id, &claim, &id(), wrong).is_err());
            let mut failed = verify(false, true);
            failed.defect_retest = report.defect_retest.clone();
            assert!(store.verify(task.id, &claim, &id(), failed).is_err());
        }
        store
            .verify(task.id, &claim, &id(), report)
            .unwrap()
            .latest_verification_id
            .unwrap()
    };
    let close = |round| store.review(task.id, round, Decision::ApproveAndClose, "Verified.");
    let first = submit(None);
    assert!(close(first).is_err());
    store
        .review(task.id, first, Decision::Return, "Retest")
        .unwrap();
    let second = submit(Some(retest()));
    assert!(store.detail(task.id, None).unwrap().can_close_defect);
    store
        .act_on_defect(
            did,
            retest().expected_revision,
            DefectAction::SetSeverity {
                severity: Severity::Major,
            },
        )
        .unwrap();
    assert!(close(second).is_err());
    let stale = store.detail(task.id, None).unwrap();
    assert_eq!(stale.task.status, Status::InReview);
    assert!(!stale.can_close_defect);
    store
        .review(task.id, second, Decision::Return, "Repeat")
        .unwrap();
    let third = submit(Some(retest()));
    assert!(close(second).is_err());
    let db = rusqlite::Connection::open(dir.path().join("retest.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_closure BEFORE UPDATE OF resolution ON defects
         WHEN NEW.resolution='closed' BEGIN SELECT RAISE(ABORT, 'failed closure'); END;",
    )
    .unwrap();
    assert!(matches!(close(third), Err(Error::Database(_))));
    let rolled_back = store.detail(task.id, None).unwrap();
    assert_eq!(rolled_back.task.status, Status::InReview);
    assert_eq!(rolled_back.events.items[0].id, third);
    assert_eq!(
        store.get_defect(did).unwrap().summary.status,
        DefectStatus::Converted
    );
    db.execute_batch("DROP TRIGGER fail_closure").unwrap();
    assert_eq!(close(third).unwrap().status, Status::Done);
    assert!(close(third).is_err());
    assert_eq!(
        store.get_defect(did).unwrap().summary.status,
        DefectStatus::Closed
    );
    assert_eq!(
        store.detail(task.id, None).unwrap().events.items[0].kind,
        "approved"
    );
    assert_eq!(
        store
            .edit_history(EditTarget::Defect(did), None)
            .unwrap()
            .items[0]
            .changes[0]
            .after,
        "closed"
    );
}
