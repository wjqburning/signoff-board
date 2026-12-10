use std::sync::{Arc, Barrier};

use signoff_board::{CriterionResult, Decision, Error, Status, Store, Verification};
use uuid::Uuid;

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn verify(first: bool, second: bool) -> Verification {
    Verification {
        summary: "Checked the acceptance criteria.".into(),
        checks: vec![
            CriterionResult {
                criterion: 1,
                passed: first,
                evidence: "Ran the tests.".into(),
            },
            CriterionResult {
                criterion: 2,
                passed: second,
                evidence: "Inspected the saved output.".into(),
            },
        ],
        references: vec!["branch:fix-preview".into()],
    }
}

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
