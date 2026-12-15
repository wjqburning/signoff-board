use super::*;

#[test]
fn duplicate_recommendations_follow_edits_and_merging_requires_a_current_comparison() {
    use signoff_board::MatchReason::{Description, Frame, Path, Title};

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("matches.sqlite3")).unwrap();
    let draft = |title: &str, description: &str| DefectDraft {
        title: title.into(),
        description: description.into(),
        project_id: None,
        severity: None,
    };
    let make = |title, description| {
        store
            .create_defect(draft(title, description), Default::default())
            .unwrap()
    };
    let evidence = "切换到离线模式后导出文件时卡死";
    let first = make("导出失败", evidence);
    let target = first.summary.id;
    let source = make("界面无响应", evidence);
    let id = source.summary.id;
    assert_eq!(source.possible_duplicates[0].match_reasons, [Description]);

    let revised = store
        .edit_defect(
            target,
            first.edit_revision,
            draft("登录报错", r"C:\app\src\auth.ts:101"),
            Default::default(),
        )
        .unwrap();
    assert!(store.get_defect(id).unwrap().possible_duplicates.is_empty());
    let path = make("Token lost", "/tmp/src/auth.ts:55:2");
    assert_eq!(path.possible_duplicates[0].match_reasons, [Path]);
    let mixed = make("卡住", "切换到离线模式后导出文件时卡死 (src/auth.ts:55)");
    let reasons = |other| {
        &mixed
            .possible_duplicates
            .iter()
            .find(|candidate| candidate.summary.id == other)
            .unwrap()
            .match_reasons
    };
    assert_eq!(reasons(id), &[Description]);
    assert_eq!(reasons(target), &[Path]);
    let stack = make("Lookup", "at async Session.fetch (app/old.js:12)");
    let trace = make("Disconnect", "at Session.fetch (lib/index.ts:99)");
    assert_eq!(trace.possible_duplicates[0].summary.id, stack.summary.id);
    assert!(trace.possible_duplicates[0].match_reasons.contains(&Frame));
    let both = make("登录报错", "see src/auth.ts");
    assert_eq!(both.possible_duplicates[0].summary.id, target);
    assert!(both.possible_duplicates[0].match_reasons.contains(&Title));
    assert!(both.possible_duplicates[0].match_reasons.contains(&Path));

    let merge = |original_revision| {
        store.act_on_defect(
            id,
            source.edit_revision,
            DefectAction::Duplicate {
                original_id: target,
                original_revision,
            },
        )
    };
    assert!(matches!(
        merge(first.edit_revision),
        Err(Error::Conflict(_))
    ));
    let task = store.convert_defect(target, revised.edit_revision).unwrap();
    assert!(matches!(
        merge(revised.edit_revision),
        Err(Error::Conflict(_))
    ));
    let merged = merge(store.get_defect(target).unwrap().edit_revision).unwrap();
    assert_eq!(merged.summary.duplicate_of, Some(target));
    assert_eq!(merged.description, evidence);
    let original = store.get_defect(target).unwrap();
    assert_eq!(original.merged_count, 1);
    assert_eq!(original.summary.task_id, Some(task.id));
    let reports = store
        .list_defects(DefectQuery {
            duplicate_of: Some(target),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(reports.items.len(), 1);
    assert_eq!(reports.items[0].id, id);
    let restored = store
        .act_on_defect(id, merged.edit_revision, DefectAction::Restore)
        .unwrap();
    assert_eq!(restored.summary.status, DefectStatus::NeedsReview);
    assert_eq!(restored.description, evidence);
    assert_eq!(store.get_defect(target).unwrap().merged_count, 0);
}

#[test]
fn defect_triage_is_reversible_and_prevents_invalid_conversion_and_duplicate_chains() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("triage.sqlite3")).unwrap();
    let make = |title: &str| {
        store
            .create_defect(
                DefectDraft {
                    title: title.into(),
                    description: "Evidence".into(),
                    project_id: None,
                    severity: Some(Severity::Major),
                },
                Default::default(),
            )
            .unwrap()
    };
    let original = make("Original");
    let mut report = make("Report");
    let target = original.summary.id;
    let source = report.summary.id;
    for original_id in [source, 9999] {
        assert!(
            store
                .act_on_defect(
                    source,
                    report.edit_revision,
                    DefectAction::Duplicate {
                        original_id,
                        original_revision: original.edit_revision
                    }
                )
                .is_err()
        );
    }
    for (action, state) in [
        (DefectAction::Ignore, DefectStatus::Ignored),
        (DefectAction::FalsePositive, DefectStatus::FalsePositive),
        (DefectAction::Defer, DefectStatus::Deferred),
        (
            DefectAction::Duplicate {
                original_id: target,
                original_revision: original.edit_revision,
            },
            DefectStatus::Duplicate,
        ),
    ] {
        let revision = report.edit_revision;
        report = store.act_on_defect(source, revision, action).unwrap();
        assert_eq!(report.summary.status, state);
        assert_eq!(
            report.summary.duplicate_of,
            (state == DefectStatus::Duplicate).then_some(target)
        );
        if state == DefectStatus::Duplicate {
            assert!(
                store
                    .act_on_defect(
                        target,
                        original.edit_revision,
                        DefectAction::Duplicate {
                            original_id: source,
                            original_revision: report.edit_revision,
                        }
                    )
                    .is_err()
            );
        }
        assert_eq!(
            store
                .list_defects(defects_in(DefectStatus::NeedsReview))
                .unwrap()
                .items
                .len(),
            1
        );
        let list = store
            .list_defects(DefectQuery {
                status: Some(state),
                severity: Some(Severity::Major),
                query: Some("report".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(list.items.len(), 1);
        assert_eq!(list.items[0].id, source);
        assert!(store.convert_defect(source, report.edit_revision).is_err());
        assert!(
            store
                .act_on_defect(source, revision, DefectAction::Restore)
                .is_err()
        );
        report = store
            .act_on_defect(source, report.edit_revision, DefectAction::Restore)
            .unwrap();
        assert_eq!(report.summary.status, DefectStatus::NeedsReview);
        assert_eq!(report.summary.duplicate_of, None);
        assert_eq!(report.description, "Evidence");
    }
    assert!(store.list(Status::Planned, None).unwrap().items.is_empty());
}

#[test]
fn defect_verification_requires_completed_work_and_keeps_evidence_on_return() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("verification.sqlite3");
    let store = Store::open(&path).unwrap();
    let report = store
        .create_defect(
            DefectDraft {
                title: "Bug".into(),
                description: "Evidence".into(),
                project_id: None,
                severity: Some(Severity::Critical),
            },
            Default::default(),
        )
        .unwrap();
    let defect_id = report.summary.id;
    let task = store
        .convert_defect(defect_id, report.edit_revision)
        .unwrap();
    let linked = store.get_defect(defect_id).unwrap();
    assert_eq!(linked.summary.status, DefectStatus::Converted);
    let edited = store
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
        .advance_task(task.id, edited.edit_revision, TaskAction::MarkReady)
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    assert!(
        store
            .act_on_defect(defect_id, linked.edit_revision, DefectAction::Verify)
            .is_err()
    );
    let verification_id = submitted.latest_verification_id.unwrap();
    store
        .review(task.id, verification_id, Decision::Approve, "")
        .unwrap();
    let pending = store.get_defect(defect_id).unwrap();
    assert_eq!(pending.summary.status, DefectStatus::AwaitingVerification);
    assert!(
        store
            .act_on_defect(
                defect_id,
                pending.edit_revision,
                DefectAction::Return { reason: " ".into() }
            )
            .is_err()
    );
    let returned = store
        .act_on_defect(
            defect_id,
            pending.edit_revision,
            DefectAction::Return {
                reason: "Still reproducible".into(),
            },
        )
        .unwrap();
    assert_eq!(returned.summary.status, DefectStatus::Converted);
    let detail = store.detail(task.id, None).unwrap();
    assert_eq!(detail.task.status, Status::Ready);
    assert_eq!(detail.task.agent, None);
    assert_eq!(detail.latest_return.unwrap().note, "Still reproducible");
    assert_eq!(detail.latest_verification.unwrap().id, verification_id);
    let started = store
        .advance_task(task.id, detail.task.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    let archived = archive_current(&store, task.id).unwrap();
    assert!(
        store
            .act_on_defect(defect_id, pending.edit_revision, DefectAction::Verify)
            .is_err()
    );
    let pending = store.get_defect(defect_id).unwrap();
    assert_eq!(pending.summary.status, DefectStatus::AwaitingVerification);
    let closed = store
        .act_on_defect(defect_id, pending.edit_revision, DefectAction::Verify)
        .unwrap();
    assert_eq!(closed.summary.status, DefectStatus::Closed);
    let closed = store
        .edit_defect(
            defect_id,
            closed.edit_revision,
            DefectDraft {
                title: "More context".into(),
                description: "Verified in prod".into(),
                project_id: None,
                severity: Some(Severity::Minor),
            },
            Default::default(),
        )
        .unwrap();
    assert_eq!(closed.summary.task_id, Some(task.id));
    assert_eq!(closed.summary.severity, Some(Severity::Minor));
    let reopened = Store::open(&path).unwrap();
    assert_eq!(
        reopened.get_defect(defect_id).unwrap().summary.status,
        DefectStatus::Closed
    );
    assert!(
        store
            .act_on_defect(defect_id, closed.edit_revision, DefectAction::Restore)
            .is_err()
    );
    store
        .delete_archived_task(task.id, archived.edit_revision)
        .unwrap();
    assert_eq!(
        store.get_defect(defect_id).unwrap().summary.status,
        DefectStatus::NeedsReview
    );
}

#[test]
fn defect_search_filters_before_pagination_and_respects_conversion_status() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("defects-search.sqlite3")).unwrap();
    let create = |title: String| {
        store
            .create_defect(
                DefectDraft {
                    severity: None,
                    title,
                    description: String::new(),
                    project_id: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let matching = (0..53)
        .map(|index| {
            let defect = create(format!("Sidebar label {index}"));
            create(format!("Unrelated report {index}"));
            defect.summary.id
        })
        .collect::<Vec<_>>();
    let first = store
        .list_defects(DefectQuery {
            status: Some(DefectStatus::NeedsReview),
            query: Some("sidebar LABEL".to_owned()),
            ..Default::default()
        })
        .unwrap();
    let next = store
        .list_defects(DefectQuery {
            status: Some(DefectStatus::NeedsReview),
            before_id: first.next_before_id,
            query: Some("sidebar label".to_owned()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(first.items.len(), 50);
    assert!(next.next_before_id.is_none());
    let ids = first
        .items
        .into_iter()
        .chain(next.items)
        .map(|defect| defect.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, matching.iter().rev().copied().collect::<Vec<_>>());

    let selected = store.get_defect(matching[0]).unwrap();
    let number = format!("#{}", selected.summary.id);
    assert_eq!(
        store
            .list_defects(DefectQuery {
                status: Some(DefectStatus::NeedsReview),
                query: Some(number.to_owned()),
                ..Default::default()
            })
            .unwrap()
            .items[0]
            .id,
        selected.summary.id
    );
    let task = store
        .convert_defect(selected.summary.id, selected.edit_revision)
        .unwrap();
    assert!(
        store
            .list_defects(DefectQuery {
                status: Some(DefectStatus::NeedsReview),
                query: Some(number.to_owned()),
                ..Default::default()
            })
            .unwrap()
            .items
            .is_empty()
    );
    let converted = store
        .list_defects(DefectQuery {
            status: Some(DefectStatus::Converted),
            query: Some(number.to_owned()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(converted.items.len(), 1);
    assert_eq!(converted.items[0].task_id, Some(task.id));
}

#[test]
fn defect_reports_wait_for_human_conversion_and_create_one_linked_task() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("defects.sqlite3")).unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Project with a defect".into(),
            ..ProjectDraft::default()
        })
        .unwrap();
    let draft = |title: &str| DefectDraft {
        severity: None,
        title: title.into(),
        description: "## Reproduction\n\n1. Open the board.\n2. Inspect the result.".into(),
        project_id: Some(project.id),
    };
    let manual = store
        .create_defect(draft("Manual observation"), Default::default())
        .unwrap();
    assert!(manual.summary.reporting_agent.is_none());
    let request = id();
    let report = store
        .report_defect(draft("Agent observation"), "Codex", &request)
        .unwrap();
    let defect_id = report.summary.id;
    assert_eq!(report.summary.reporting_agent.as_deref(), Some("Codex"));
    assert!(report.summary.task_id.is_none());
    assert_eq!(
        store
            .report_defect(draft("Agent observation"), "Codex", &request)
            .unwrap()
            .summary
            .id,
        defect_id
    );
    assert!(matches!(
        store.report_defect(draft("Different observation"), "Codex", &request),
        Err(Error::Conflict(_))
    ));
    assert_eq!(
        store
            .list_defects(defects_in(DefectStatus::NeedsReview))
            .unwrap()
            .items
            .len(),
        2
    );
    assert!(
        store
            .list_defects(defects_in(DefectStatus::Converted))
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        store
            .board()
            .unwrap()
            .iter()
            .all(|lane| lane.page.items.is_empty())
    );

    let revised = store
        .edit_defect(
            defect_id,
            report.edit_revision,
            draft("Confirmed observation"),
            Default::default(),
        )
        .unwrap();
    assert!(matches!(
        store.convert_defect(defect_id, report.edit_revision),
        Err(Error::Conflict(_))
    ));
    let revision = revised.edit_revision;
    let gate = Arc::new(Barrier::new(2));
    let threads = (0..2)
        .map(|_| {
            let store = store.clone();
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                gate.wait();
                store.convert_defect(defect_id, revision).unwrap()
            })
        })
        .collect::<Vec<_>>();
    let tasks = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect::<Vec<_>>();
    let task = &tasks[0];
    assert_eq!(task.id, tasks[1].id);
    assert_eq!(task.defect_id, Some(defect_id));
    assert_eq!(task.status, Status::Planned);
    assert_eq!(task.title, revised.summary.title);
    assert_eq!(task.description, revised.description);
    assert_eq!(task.project.as_ref().unwrap().id, project.id);
    assert!(task.criteria.is_empty());
    assert_eq!(
        store.get_defect(defect_id).unwrap().summary.task_id,
        Some(task.id)
    );
    assert_eq!(store.list(Status::Planned, None).unwrap().items.len(), 1);
    assert_eq!(
        store
            .list_defects(defects_in(DefectStatus::NeedsReview))
            .unwrap()
            .items[0]
            .id,
        manual.summary.id
    );
    assert_eq!(
        store
            .list_defects(defects_in(DefectStatus::Converted))
            .unwrap()
            .items[0]
            .id,
        defect_id
    );
    assert_eq!(
        store
            .report_defect(draft("Agent observation"), "Codex", &request)
            .unwrap()
            .summary
            .task_id,
        Some(task.id)
    );
    let updated = store
        .edit_defect(
            defect_id,
            revision + 1,
            draft("Changed evidence"),
            Default::default(),
        )
        .unwrap();
    assert_eq!(updated.summary.task_id, Some(task.id));
    assert_eq!(updated.summary.status, DefectStatus::Converted);
    assert_eq!(store.detail(task.id, None).unwrap().task.title, task.title);
    assert!(matches!(
        store.edit_defect(defect_id, revision + 1, draft("Stale"), Default::default()),
        Err(Error::Conflict(_))
    ));
    let edits = store
        .edit_history(EditTarget::Defect(defect_id), None)
        .unwrap();
    assert_eq!(edits.items[0].changes[0].after, "Changed evidence");

    let started = store
        .advance_task(task.id, task.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    let archived = archive_current(&store, task.id).unwrap();
    assert_eq!(archived.defect_id, Some(defect_id));
    assert_eq!(
        store.get_defect(defect_id).unwrap().summary.task_id,
        Some(archived.id)
    );
    let pending = store.get_defect(defect_id).unwrap();
    assert_eq!(pending.summary.status, DefectStatus::AwaitingVerification);
    store
        .act_on_defect(
            defect_id,
            pending.edit_revision,
            DefectAction::Return {
                reason: "Reproduced after archiving".into(),
            },
        )
        .unwrap();
    let reopened = store.detail(task.id, None).unwrap();
    assert_eq!(reopened.task.status, Status::Planned);
    assert_eq!(reopened.task.archived_at, None);
    assert_eq!(reopened.task.defect_id, Some(defect_id));
    assert_eq!(
        reopened.latest_return.unwrap().note,
        "Reproduced after archiving"
    );
}

#[test]
fn deleting_an_archived_task_preserves_related_tasks_and_reopens_its_defect() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("delete-archive.sqlite3");
    let store = Store::open(&path).unwrap();
    let report = store
        .report_defect(
            DefectDraft {
                severity: None,
                title: "Original defect".into(),
                description: "The original evidence.".into(),
                project_id: None,
            },
            "Codex",
            &id(),
        )
        .unwrap();
    let defect_id = report.summary.id;
    let task = store
        .convert_defect(defect_id, report.edit_revision)
        .unwrap();
    let converted_revision = store.get_defect(defect_id).unwrap().edit_revision;
    let child = store
        .create_task(
            TaskDraft {
                title: "Child to retain".into(),
                description: String::new(),
                criteria: vec!["Retained".into()],
            },
            None,
            TaskContext::default(),
            None,
            TaskPlacement {
                parent_task_id: Some(task.id),
                ..TaskPlacement::default()
            },
            Default::default(),
        )
        .unwrap();
    store
        .update_dependency(child.id, task.id, DependencyAction::Add)
        .unwrap();
    let started = store
        .advance_task(task.id, task.edit_revision, TaskAction::Start)
        .unwrap();
    let completed = store
        .advance_task(task.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    assert!(matches!(
        store.delete_archived_task(task.id, completed.edit_revision),
        Err(Error::Conflict(_))
    ));

    let archived = archive_current(&store, task.id).unwrap();
    store
        .unarchive_task(task.id, archived.edit_revision)
        .unwrap();
    let rearchived = archive_current(&store, task.id).unwrap();
    assert!(matches!(
        store.delete_archived_task(task.id, archived.edit_revision),
        Err(Error::Conflict(_))
    ));
    assert_eq!(
        store.get_defect(defect_id).unwrap().summary.task_id,
        Some(task.id)
    );
    assert!(!store.detail(task.id, None).unwrap().events.items.is_empty());

    store
        .delete_archived_task(task.id, rearchived.edit_revision)
        .unwrap();
    assert!(matches!(
        store.detail(task.id, None),
        Err(Error::NotFound(_))
    ));
    let child = store.detail(child.id, None).unwrap();
    assert!(child.relations.parent.is_none() && child.relations.prerequisites.is_empty());
    let report = store.get_defect(defect_id).unwrap();
    assert!(report.summary.task_id.is_none());
    assert_eq!(report.description, "The original evidence.");
    assert_eq!(report.summary.reporting_agent.as_deref(), Some("Codex"));
    assert_eq!(
        store
            .list_defects(defects_in(DefectStatus::NeedsReview))
            .unwrap()
            .items[0]
            .id,
        defect_id
    );
    assert!(
        store
            .list_defects(defects_in(DefectStatus::Converted))
            .unwrap()
            .items
            .is_empty()
    );
    assert!(matches!(
        store.convert_defect(defect_id, converted_revision),
        Err(Error::Conflict(_))
    ));
    let recaptured = store
        .convert_defect(defect_id, report.edit_revision)
        .unwrap();
    assert_ne!(recaptured.id, task.id);

    let connection = rusqlite::Connection::open(&path).unwrap();
    let removed_events: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM task_events WHERE task_id = ?1",
            [task.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(removed_events, 0);
}

#[test]
fn canceling_a_repair_returns_the_defect_to_triage_and_keeps_its_source() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("repair.sqlite3")).unwrap();
    let defect = store
        .create_defect(
            DefectDraft {
                title: "Regression".into(),
                description: "Evidence".into(),
                severity: None,
                project_id: None,
            },
            Default::default(),
        )
        .unwrap();
    let source = defect.summary.id;
    let fix = store.convert_defect(source, defect.edit_revision).unwrap();
    let started = store
        .advance_task(fix.id, fix.edit_revision, TaskAction::Start)
        .unwrap();
    let last = store.detail(fix.id, None).unwrap().events.items[0].id;
    let canceled = store
        .advance_task(
            fix.id,
            started.edit_revision,
            TaskAction::Cancel {
                reason: "Wrong approach".into(),
                expected_event_id: Some(last),
            },
        )
        .unwrap();
    assert_eq!(canceled.defect_id, Some(source));
    let pending = store.get_defect(source).unwrap();
    assert_eq!(pending.summary.status, DefectStatus::NeedsReview);
    assert_eq!(pending.summary.task_id, None);
    let replacement = store.convert_defect(source, pending.edit_revision).unwrap();
    store
        .delete_archived_task(fix.id, canceled.edit_revision)
        .unwrap();
    let started = store
        .advance_task(replacement.id, replacement.edit_revision, TaskAction::Start)
        .unwrap();
    let done = store
        .advance_task(replacement.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    assert!(
        store
            .advance_task(done.id, done.edit_revision, TaskAction::Reopen)
            .is_err()
    );
    assert_eq!(
        store.get_defect(source).unwrap().summary.status,
        DefectStatus::AwaitingVerification
    );
}
