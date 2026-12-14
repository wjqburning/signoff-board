use std::{
    collections::HashMap,
    sync::{Arc, Barrier},
};

use signoff_board::{
    BoardScope, CardChanges, CriterionResult, DashboardPages, Decision, DefectAction, DefectDraft,
    DefectQuery, DefectStatus, DependencyAction, DuePeriod, EditTarget, Error, InitialStatus,
    Priority, ProjectDraft, ProjectFilters, SearchHit, Severity, SourceKind, Status, Store,
    TaskAction, TaskContext, TaskDraft, TaskEditOptions, TaskFilters, TaskPlacement, TaskSchedule,
    Verification,
};
use uuid::Uuid;

fn defects_in(status: DefectStatus) -> DefectQuery {
    DefectQuery {
        status: Some(status),
        ..Default::default()
    }
}

fn id() -> String {
    Uuid::new_v4().to_string()
}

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
    store.archive_task(task.id).unwrap();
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
    let archived = store.archive_task(task.id).unwrap();
    assert!(matches!(
        edit(archived.edit_revision, r#"{"priority":"high"}"#),
        Err(Error::Conflict(_))
    ));
}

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
    let archived = store.archive_task(task.id).unwrap();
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
    let archived = store.archive_task(task.id).unwrap();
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
    store.archive_task(task.id).unwrap();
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

fn verify(first: bool, second: bool) -> Verification {
    Verification {
        responses: vec![],
        defect_retest: None,
        deliveries: vec![],
        files: vec![],
        commits: vec![],
        tests: vec![],
        summary: "Checked the acceptance criteria.".into(),
        checks: vec![
            CriterionResult::Individual {
                criterion: 1,
                passed: first,
                evidence: "Ran the tests.".into(),
            },
            CriterionResult::Individual {
                criterion: 2,
                passed: second,
                evidence: "Inspected the saved output.".into(),
            },
        ],
        references: vec!["branch:fix-preview".into()],
    }
}

#[test]
fn dashboard_counts_every_match_and_pages_each_group_independently() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("dashboard.sqlite3")).unwrap();
    let today = "2028-02-29";
    let first = || {
        store
            .dashboard_snapshot(today, &DashboardPages::default())
            .unwrap()
    };
    assert_eq!(first().planned.total, 0);
    assert!(matches!(
        store.dashboard_snapshot("2028-02-30", &DashboardPages::default()),
        Err(Error::Invalid(_))
    ));
    let mut tasks = Vec::new();
    for index in 0..5 {
        tasks.push(
            store
                .create_task(
                    TaskDraft {
                        title: format!("Task {index}"),
                        description: String::new(),
                        criteria: vec![],
                    },
                    None,
                    TaskContext::default(),
                    None,
                    TaskPlacement {
                        status: InitialStatus::Planned,
                        planned_date: Some(today.into()),
                        due_date: Some("2028-02-28".into()),
                        ..Default::default()
                    },
                    Default::default(),
                )
                .unwrap(),
        );
    }
    let new_defect = |index| {
        store
            .create_defect(
                DefectDraft {
                    title: format!("Defect {index}"),
                    description: String::new(),
                    project_id: None,
                    severity: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let oldest = new_defect(0);
    assert_eq!(first().defects.total, 1);
    for index in 1..5 {
        new_defect(index);
    }
    let snapshot = first();
    assert_eq!(snapshot.planned.total, 5);
    assert_eq!(snapshot.planned.items.len(), 4);
    assert_eq!(snapshot.overdue.total, 5);
    assert_eq!(snapshot.defects.total, 5);
    let filters = TaskFilters {
        query: Some("No matching task".into()),
        ..Default::default()
    };
    assert_eq!(
        store
            .board_snapshot(None, &filters, &HashMap::new(), BoardScope::Board)
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(
        store
            .today_snapshot(today, &filters, &HashMap::default())
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(
        store
            .week_snapshot(today, &filters, &HashMap::default())
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(
        store
            .calendar_snapshot(today, &filters, 1)
            .unwrap()
            .pending
            .defects,
        5
    );
    assert_eq!(snapshot.defects.items[0].title, "Defect 4");
    let pages = DashboardPages {
        planned: 2,
        defects: 2,
        ..Default::default()
    };
    let next = store.dashboard_snapshot(today, &pages).unwrap();
    assert_eq!(next.planned.items.len(), 1);
    assert_eq!(next.planned.items[0].id, tasks[0].id);
    assert_eq!(next.overdue.page, 1);
    assert_eq!(next.overdue.items[0].id, tasks[4].id);
    assert_eq!(next.defects.items[0].id, oldest.summary.id);
    store
        .act_on_defect(
            oldest.summary.id,
            oldest.edit_revision,
            DefectAction::Ignore,
        )
        .unwrap();
    let personal = store
        .advance_task(tasks[0].id, tasks[0].edit_revision, TaskAction::Start)
        .unwrap();
    assert_eq!(first().agent.total, 0);
    store
        .advance_task(personal.id, personal.edit_revision, TaskAction::Complete)
        .unwrap();
    let changed = store.dashboard_snapshot(today, &pages).unwrap();
    assert_eq!((changed.planned.total, changed.planned.page), (4, 1));
    assert_eq!(changed.overdue.total, 4);
    assert_eq!(
        store
            .board_snapshot(None, &filters, &HashMap::new(), BoardScope::Board)
            .unwrap()
            .pending
            .defects,
        4
    );
    assert_eq!((changed.defects.total, changed.defects.page), (4, 1));
    store.archive_task(personal.id).unwrap();
    let tomorrow = store.dashboard_snapshot("2028-03-01", &pages).unwrap();
    assert_eq!(tomorrow.planned.total, 0);
    assert_eq!(tomorrow.overdue.total, 4);
}

#[test]
fn dashboard_queue_filters_before_paging_and_finds_the_next_remaining_item() {
    use signoff_board::{QueueKey, QueueKind, QueueQuery};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("queue.sqlite3")).unwrap();
    let project = store
        .create_project(ProjectDraft {
            name: "Queue".into(),
            ..Default::default()
        })
        .unwrap();
    let report = |project_id, n| {
        store
            .create_defect(
                DefectDraft {
                    title: format!("Issue {n}"),
                    description: "Reproduction".into(),
                    project_id,
                    severity: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let unassigned = report(None, 0);
    let issues: Vec<_> = (1..=15).map(|n| report(Some(project.id), n)).collect();
    let queue = |query| {
        store
            .dashboard_snapshot(
                "2028-02-29",
                &DashboardPages {
                    queue: Some(query),
                    ..Default::default()
                },
            )
            .unwrap()
            .queue
            .unwrap()
    };
    let filtered = |after: Option<usize>| {
        queue(QueueQuery {
            kind: Some(QueueKind::NeedsReview),
            project_id: Some(project.id),
            after: after.map(|n| QueueKey {
                attention: false,
                kind: QueueKind::NeedsReview,
                id: issues[n].summary.id,
            }),
            ..Default::default()
        })
    };
    let none = queue(QueueQuery {
        project_id: Some(0),
        ..Default::default()
    });
    assert_eq!(none.group.total, 1);
    assert_eq!(none.group.items[0].id, unassigned.summary.id);
    assert_eq!(filtered(None).group.total, 15);
    assert_eq!(filtered(None).group.pages, 2);
    let resolve = |n: usize| {
        let item = &issues[n];
        store
            .act_on_defect(item.summary.id, item.edit_revision, DefectAction::Ignore)
            .unwrap();
    };
    resolve(12);
    let next = filtered(Some(12));
    assert_eq!(next.group.page, 2);
    assert_eq!(next.group.items[next.next_index].id, issues[13].summary.id);
    // Another reviewer removes a previous entry and the original successor.
    resolve(0);
    resolve(13);
    let moved = filtered(Some(12));
    assert_eq!(moved.group.page, 1);
    assert_eq!(
        moved.group.items[moved.next_index].id,
        issues[14].summary.id
    );
    resolve(14);
    let wrapped = filtered(Some(14));
    assert_eq!(
        wrapped.group.items[wrapped.next_index].id,
        issues[1].summary.id
    );
    assert_eq!(wrapped.group.total, 11);
}

#[test]
fn dashboard_tracks_agent_work_through_review_and_approval() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("dashboard.sqlite3")).unwrap();
    let snapshot = || {
        store
            .dashboard_snapshot("2028-02-29", &DashboardPages::default())
            .unwrap()
    };
    let task = store
        .create("Test", "", vec!["First".into(), "Second".into()])
        .unwrap();
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let running = snapshot();
    assert_eq!(running.agent.total, 1);
    assert_eq!(running.agent.items[0].agent.as_deref(), Some("Codex"));
    assert_eq!(running.review.total, 0);
    let submitted = store
        .verify(task.id, &claim, &id(), verify(true, true))
        .unwrap();
    let waiting = snapshot();
    let pending = || {
        store
            .board_snapshot(
                Some(Status::Ready),
                &TaskFilters::default(),
                &HashMap::new(),
                BoardScope::Board,
            )
            .unwrap()
            .pending
    };
    assert_eq!(pending().review, 1);
    assert_eq!(waiting.agent.total, 0);
    assert_eq!(waiting.review.total, 1);
    assert_eq!(waiting.review.items[0].id, task.id);
    assert!(waiting.review.items[0].submitted_for_review_at.is_some());
    store
        .review(
            task.id,
            submitted.latest_verification_id.unwrap(),
            Decision::Approve,
            "",
        )
        .unwrap();
    assert_eq!(snapshot().review.total, 0);
    assert_eq!(pending().review, 0);
}

#[test]
fn dashboard_only_lists_current_interruptions_and_uses_agent_events_for_progress() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("interruptions.sqlite3")).unwrap();
    let snapshot = || {
        store
            .dashboard_snapshot("2028-02-29", &DashboardPages::default())
            .unwrap()
    };
    let task = store
        .create("Review", "", vec!["First".into(), "Second".into()])
        .unwrap();
    assert_eq!(snapshot().interrupted.total, 0);
    let claim = id();
    store.claim(task.id, "Codex", &claim).unwrap();
    let progress = store
        .progress(task.id, &claim, &id(), "Running tests")
        .unwrap();
    store
        .set_today_plan(task.id, progress.edit_revision, "2028-02-29", true)
        .unwrap();
    let running = snapshot();
    assert_eq!(running.activity[&task.id].kind, "progress");
    assert_eq!(running.activity[&task.id].note, "Running tests");
    let claim_event = store
        .detail(task.id, None)
        .unwrap()
        .active_claim_event_id
        .unwrap();
    store
        .release_claim(task.id, claim_event, "Lost session")
        .unwrap();
    let released = snapshot();
    assert_eq!(released.agent.total, 0);
    assert_eq!(released.interrupted.items[0].id, task.id);
    assert_eq!(released.activity[&task.id].agent, "Codex");
    assert_eq!(released.activity[&task.id].kind, "released");
    assert_eq!(released.activity[&task.id].note, "Lost session");

    let new_claim = id();
    store.claim(task.id, "Another Agent", &new_claim).unwrap();
    assert_eq!(snapshot().interrupted.total, 0);
    store
        .verify(task.id, &new_claim, &id(), verify(false, true))
        .unwrap();
    assert_eq!(snapshot().agent.total, 1);
    let submitted = store
        .verify(task.id, &new_claim, &id(), verify(true, true))
        .unwrap();
    assert_eq!(snapshot().review.total, 1);
    let returned = store
        .review(
            task.id,
            submitted.latest_verification_id.unwrap(),
            Decision::Return,
            "Retry",
        )
        .unwrap();
    let interrupted = snapshot();
    assert_eq!(interrupted.interrupted.total, 1);
    assert_eq!(interrupted.activity[&task.id].agent, "Another Agent");
    assert_eq!(interrupted.activity[&task.id].kind, "returned");
    store
        .advance_task(task.id, returned.edit_revision, TaskAction::Plan)
        .unwrap();
    assert_eq!(snapshot().interrupted.total, 0);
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
    store.archive_task(first.id).unwrap();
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
        store.archive_task(task.id),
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
        store.archive_task(task.id),
        Err(Error::Conflict(_))
    ));
    store
        .review(task.id, verification_id, Decision::Approve, "Looks good.")
        .unwrap();
    let original = store.detail(task.id, None).unwrap();
    assert_eq!(store.list(Status::Done, None).unwrap().items[0].id, task.id);

    let archived = store.archive_task(task.id).unwrap();
    assert_eq!(archived.status, Status::Done);
    assert!(archived.archived_at.is_some());
    assert_eq!(
        store.archive_task(task.id).unwrap().archived_at,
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

    let archived = store.archive_task(task.id).unwrap();
    store
        .unarchive_task(task.id, archived.edit_revision)
        .unwrap();
    let rearchived = store.archive_task(task.id).unwrap();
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
        store.archive_task(task.id).unwrap();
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

#[test]
fn releases_a_migrated_claim_and_protects_later_assignments() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("board.sqlite3");
    let old_claim = id();
    let legacy = rusqlite::Connection::open(&path).unwrap();
    legacy
        .execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../src/migrations/002-task-context.sql"))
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
        .execute_batch(include_str!("../src/schema.sql"))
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
fn project_overview_and_filtered_pages_keep_totals_and_projects_separate() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("projects.sqlite3")).unwrap();
    let project = |name: &str, repository| {
        store
            .create_project(ProjectDraft {
                name: name.into(),
                repository,
                ..ProjectDraft::default()
            })
            .unwrap()
            .id
    };
    let alpha = project("Alpha", Some(directory.path().to_str().unwrap().into()));
    let beta = project("Beta", Some("https://example.com/beta".into()));
    let empty = project("Empty", None);
    let task = |project_id, priority, due: Option<&str>| {
        store
            .create_task(
                TaskDraft {
                    title: "Login".into(),
                    description: String::new(),
                    criteria: vec![],
                },
                Some(project_id),
                TaskContext::default(),
                None,
                TaskPlacement {
                    status: InitialStatus::Planned,
                    priority,
                    due_date: due.map(str::to_owned),
                    ..TaskPlacement::default()
                },
                Default::default(),
            )
            .unwrap()
    };
    let report = |project_id| {
        store
            .create_defect(
                DefectDraft {
                    title: "Session expired".into(),
                    description: String::new(),
                    project_id: Some(project_id),
                    severity: None,
                },
                Default::default(),
            )
            .unwrap()
    };
    let first = task(alpha, Priority::High, Some("2000-01-01"));
    let original = report(alpha);
    for _ in 0..12 {
        task(alpha, Priority::High, None);
        report(alpha);
    }
    task(beta, Priority::High, Some("2000-01-01"));
    report(beta);
    task(alpha, Priority::Low, Some("9999-12-31"));
    let done = task(alpha, Priority::High, Some("2000-01-01"));
    let started = store
        .advance_task(done.id, done.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(done.id, started.edit_revision, TaskAction::Complete)
        .unwrap();
    store.archive_task(done.id).unwrap();
    let ignored = report(alpha);
    store
        .act_on_defect(
            ignored.summary.id,
            ignored.edit_revision,
            DefectAction::Ignore,
        )
        .unwrap();

    let board = store
        .board_snapshot(
            None,
            &TaskFilters {
                project_id: Some(beta),
                ..TaskFilters::default()
            },
            &HashMap::new(),
            BoardScope::Board,
        )
        .unwrap();
    let projects = store.list_projects().unwrap();
    assert!(
        projects
            .iter()
            .eq(board.projects.iter().map(|item| &item.project))
    );
    assert_eq!(
        store.detail(first.id, None).unwrap().task.project.as_ref(),
        projects.first()
    );
    let counts = |id| {
        let item = board
            .projects
            .iter()
            .find(|item| item.project.id == id)
            .unwrap();
        assert_eq!(
            item.repository_shortcuts,
            id == alpha && cfg!(target_os = "macos")
        );
        (
            item.project.task_count,
            item.unfinished_count,
            item.overdue_count,
            item.pending_defect_count,
        )
    };
    assert_eq!(counts(alpha), (15, 14, 1, 13));
    assert_eq!(counts(beta), (1, 1, 1, 1));
    assert_eq!(counts(empty), (0, 0, 0, 0));

    let filters = ProjectFilters {
        tag: None,
        task_query: Some(" LOGin ".into()),
        task_status: Some(Status::Planned),
        priority: Some(Priority::High),
        defect_query: Some("Expir".into()),
        defect_status: Some(DefectStatus::NeedsReview),
    };
    let page = store.project_snapshot(alpha, None, None, &filters).unwrap();
    assert_eq!((page.task_count, page.defect_count), (13, 13));
    assert_eq!((page.tasks.items.len(), page.defects.items.len()), (12, 12));
    let next = store
        .project_snapshot(
            alpha,
            page.tasks.next_before_id,
            page.defects.next_before_id,
            &filters,
        )
        .unwrap();
    assert_eq!((next.task_count, next.defect_count), (13, 13));
    assert_eq!((next.tasks.items.len(), next.defects.items.len()), (1, 1));
    assert_eq!(next.tasks.items[0].id, first.id);
    assert_eq!(next.defects.items[0].id, original.summary.id);
    assert_eq!(
        (next.tasks.next_before_id, next.defects.next_before_id),
        (None, None)
    );

    let specific = ProjectFilters {
        task_query: Some(format!("#{}", done.id)),
        task_status: Some(Status::Done),
        defect_query: Some(format!("#{}", ignored.summary.id)),
        defect_status: Some(DefectStatus::Ignored),
        ..ProjectFilters::default()
    };
    let result = store
        .project_snapshot(alpha, None, None, &specific)
        .unwrap();
    assert_eq!((result.task_count, result.defect_count), (1, 1));
    assert_eq!(result.tasks.items[0].id, done.id);
    assert!(result.tasks.items[0].archived_at.is_some());
    assert_eq!(result.defects.items[0].id, ignored.summary.id);
    let other = store.project_snapshot(beta, None, None, &specific).unwrap();
    assert_eq!((other.task_count, other.defect_count), (0, 0));
    assert!(other.tasks.items.is_empty() && other.defects.items.is_empty());
}

#[test]
fn project_title_and_agent_filters_apply_before_pagination() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("board.sqlite3")).unwrap();
    let boards = store
        .create_project(ProjectDraft {
            name: "Boards".into(),
            ..ProjectDraft::default()
        })
        .unwrap();
    let mut matches = Vec::new();
    for number in 0..55 {
        let task = store
            .create_task(
                TaskDraft {
                    title: format!("Preview {number}"),
                    description: String::new(),
                    criteria: vec!["It works".into()],
                },
                Some(boards.id),
                TaskContext::default(),
                None,
                Default::default(),
                Default::default(),
            )
            .unwrap();
        store.claim(task.id, "Codex", &id()).unwrap();
        matches.push(task.id);
    }
    let unrelated = store
        .create("Preview elsewhere", "", vec!["It works".into()])
        .unwrap();
    store.claim(unrelated.id, "Codex", &id()).unwrap();
    let other_agent = store
        .create_task(
            TaskDraft {
                title: "Preview with another agent".into(),
                description: String::new(),
                criteria: vec!["It works".into()],
            },
            Some(boards.id),
            TaskContext::default(),
            None,
            Default::default(),
            Default::default(),
        )
        .unwrap();
    store.claim(other_agent.id, "Other", &id()).unwrap();
    matches.reverse();
    let filters = TaskFilters {
        tag: None,
        query: Some("preview".into()),
        project_id: Some(boards.id),
        agent: Some("Codex".into()),
    };
    let board = store
        .board_snapshot(
            Some(Status::InProgress),
            &filters,
            &HashMap::new(),
            BoardScope::Board,
        )
        .unwrap();
    assert_eq!(board.lanes.len(), 1);
    assert_eq!(board.projects.len(), 1);
    assert_eq!(board.projects[0].project.name, "Boards");
    assert_eq!(board.projects[0].project.task_count, 56);
    assert_eq!(board.agents, ["Codex", "Other"]);
    let first = &board.lanes[0].page;
    assert_eq!(
        first.items.iter().map(|item| item.id).collect::<Vec<_>>(),
        matches[..50]
    );
    let next = store
        .list_board_tasks(Status::InProgress, first.next_before_id, &filters, true)
        .unwrap();
    assert_eq!(
        next.items.iter().map(|item| item.id).collect::<Vec<_>>(),
        matches[50..]
    );
    assert!(next.next_before_id.is_none());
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

#[test]
fn v7_migration_extracts_projects_and_project_crud_stays_consistent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("legacy-v6.sqlite3");
    let legacy = rusqlite::Connection::open(&path).unwrap();
    legacy
        .execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../src/migrations/002-task-context.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../src/migrations/003-release-claim.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../src/migrations/004-task-archive.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../src/migrations/005-task-source.sql"))
        .unwrap();
    legacy
        .execute_batch(include_str!("../src/migrations/006-codex-launch.sql"))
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
    store.delete_project(updated.id).unwrap();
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
    let archived = store.archive_task(task.id).unwrap();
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
    let archived = store.archive_task(oldest.id).unwrap();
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
fn project_flags_duplicate_hints_and_reopening_preserve_the_link() {
    use signoff_board::PlanningAction::*;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("project.sqlite3")).unwrap();
    let project = |name: &str| {
        store
            .create_project(ProjectDraft {
                name: name.into(),
                ..Default::default()
            })
            .unwrap()
            .id
    };
    let other = project("A");
    let project_id = project("Z");
    let report = |pid, title: &str| {
        store
            .report_defect(
                DefectDraft {
                    severity: None,
                    title: title.into(),
                    description: "repro".into(),
                    project_id: Some(pid),
                },
                "Codex",
                &id(),
            )
            .unwrap()
    };
    report(other, "App crash");
    let original = report(project_id, "App crash");
    assert!(original.possible_duplicates.is_empty());
    let similar = report(project_id, "APP crash on save");
    assert_eq!(
        similar.possible_duplicates[0].summary.id,
        original.summary.id
    );
    assert_eq!(similar.summary.status, DefectStatus::NeedsReview);
    let did = original.summary.id;
    let task = store.convert_defect(did, original.edit_revision).unwrap();
    let task = store
        .advance_task(task.id, task.edit_revision, TaskAction::Start)
        .unwrap();
    store
        .advance_task(task.id, task.edit_revision, TaskAction::Complete)
        .unwrap();
    let defect = store.get_defect(did).unwrap();
    let closed = store
        .act_on_defect(did, defect.edit_revision, DefectAction::Verify)
        .unwrap();
    store
        .plan(Favorite {
            project_id,
            value: true,
        })
        .unwrap();
    let projects = || {
        store
            .dashboard_snapshot("2096-01-01", &Default::default())
            .unwrap()
            .projects
    };
    assert_eq!(projects()[0].project.id, project_id);
    assert_eq!(projects()[0].completed_count, 1);
    store
        .plan(ArchiveProject {
            project_id,
            value: true,
        })
        .unwrap();
    assert!(projects()[1].archived);
    store.archive_task(task.id).unwrap();
    let reopen = |reason: &str| {
        store.act_on_defect(
            did,
            closed.edit_revision,
            DefectAction::Reopen {
                reason: reason.into(),
            },
        )
    };
    assert!(reopen("  ").is_err());
    let reopened = reopen("back again").unwrap();
    assert_eq!(reopened.summary.status, DefectStatus::Converted);
    assert_eq!(reopened.summary.task_id, Some(task.id));
    assert!(reopen("stale").is_err());
    assert_eq!(
        store
            .detail(task.id, None)
            .unwrap()
            .latest_return
            .unwrap()
            .note,
        "back again"
    );
    assert_eq!(
        store
            .edit_history(EditTarget::Defect(did), None)
            .unwrap()
            .items[0]
            .changes[0]
            .before,
        "closed"
    );
    store
        .plan(ArchiveProject {
            project_id,
            value: false,
        })
        .unwrap();
    assert_eq!(projects()[0].completed_count, 0);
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
