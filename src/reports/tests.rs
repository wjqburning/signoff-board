use super::*;
use rusqlite::Connection;
use serde_json::json;

impl Store {
    fn full_report(&self, query: &ReportQuery) -> Result<WorkReport> {
        let ReportOutput::Report(report) = self.work_report(query)? else {
            panic!("Expected a report with period totals");
        };
        Ok(report)
    }
}

fn query() -> ReportQuery {
    ReportQuery {
        date: "2024-01-01".into(),
        period: Period::Day,
        locale: Some(BoardLocale::Chinese),
        project_id: None,
        page: None,
        include_markdown: true,
        after: None,
    }
}

fn event(db: &Connection, id: i64, time: &str, kind: &str, payload: Option<&str>) {
    db.execute(
        "INSERT INTO task_events(task_id,actor,kind,note,data_json,created_at)
         VALUES(?1,'Tester',?2,?3,?4,strftime('%Y-%m-%dT%H:%M:%fZ',?5,'utc'))",
        (
            id,
            kind,
            if kind == "returned" { "**Retry**" } else { "" },
            payload,
            time,
        ),
    )
    .unwrap();
}

#[test]
fn splits_at_local_midnight_and_counts_only_waiting_for_passed_reviews() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("board.db")).unwrap();
    let db = store.connect().unwrap();
    let id = store
        .create("[title](bad)", "", vec!["check".into()])
        .unwrap()
        .id;
    db.execute(
        "UPDATE task_events SET created_at='2023-12-30T00:00:00.000Z'",
        [],
    )
    .unwrap();
    let pass = json!({"summary":"**Done**","checks":[{"criterion":1,"passed":true,"evidence":"ok"}],
                      "commits":["a1b2c3"],"references":["javascript:void(0)","https://example.org/pr/4"]}).to_string();
    let fail =
        json!({"summary":"Failed","checks":[{"criterion":1,"passed":false,"evidence":"error"}]})
            .to_string();
    event(&db, id, "2023-12-31 23:00", "claimed", None);
    event(
        &db,
        id,
        "2024-01-01 01:00",
        "progress",
        Some(r#""waiting_input""#),
    );
    event(
        &db,
        id,
        "2024-01-01 03:00",
        "progress",
        Some(r#""blocked""#),
    );
    event(&db, id, "2024-01-01 04:00", "progress", None);
    event(
        &db,
        id,
        "2024-01-01 05:00",
        "agent_verification",
        Some(&fail),
    );
    event(
        &db,
        id,
        "2024-01-01 06:00",
        "agent_verification",
        Some(&pass),
    );
    event(&db, id, "2024-01-01 07:00", "returned", None);
    event(&db, id, "2024-01-01 08:00", "claimed", None);
    event(
        &db,
        id,
        "2024-01-01 09:00",
        "agent_verification",
        Some(&pass),
    );
    event(&db, id, "2024-01-02 00:00", "approved", None);
    let day = store.full_report(&query()).unwrap();
    let t = day.totals;
    assert_eq!((t.completed, t.returns, t.fixed), (0, 1, 0));
    assert_eq!(t.spans.execution_seconds, 3 * 3600);
    assert_eq!(t.spans.input_seconds, 2 * 3600);
    assert_eq!(t.spans.review_seconds, 16 * 3600);
    assert_eq!(day.items[0].commits, ["a1b2c3"]);
    assert_eq!(day.items[0].links, ["https://example.org/pr/4"]);
    assert_eq!(day.items[0].review_note, "Retry");
    assert!(day.markdown.contains("开发日报") && day.markdown.contains("signoff://task/"));
    assert!(!day.markdown.contains("[title](bad)") && !day.markdown.contains("javascript:"));
    let week = store
        .full_report(&ReportQuery {
            date: "2024-01-07".into(),
            period: Period::Week,
            locale: None,
            ..query()
        })
        .unwrap();
    assert_eq!(
        (week.start_date.as_str(), week.end_date.as_str()),
        ("2024-01-01", "2024-01-07")
    );
    assert_eq!(week.totals.completed, 1);
    assert_eq!(week.agent_performance[0].pass_rate_pct, Some(50.0));
    assert_eq!(week.agent_performance[0].average_delivery_seconds, None);
    assert_eq!(week.agent_performance[0].timed_rounds, 0);
    assert!(week.markdown.contains("Weekly development report"));
}

#[test]
fn uses_deadline_at_completion_and_counts_verified_defects_separately() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("board.db")).unwrap();
    let db = store.connect().unwrap();
    db.execute_batch(r#"
        INSERT INTO projects(id,name,created_at,updated_at) VALUES(1,'Orchid','2023-12-01','2023-12-01');
        INSERT INTO tasks(id,title,description,criteria_json,status,created_at,updated_at,project_id,due_date)
        VALUES(1,'Fix','','[]','done','2023-12-01','2024-01-02',1,'2024-01-03');
        INSERT INTO defects(id,title,description,project_id,task_id,created_at,resolution)
        VALUES(1,'Crash','',1,1,'2023-12-01','closed');
        INSERT INTO edit_history(task_id,actor,created_at,changes_json)
        VALUES(1,'Human','2024-01-03T00:00:00.000Z','[{"field":"due_date","before":"2023-12-31","after":"2024-01-03"}]');
        INSERT INTO edit_history(defect_id,actor,created_at,changes_json)
        VALUES(1,'Human',strftime('%Y-%m-%dT%H:%M:%fZ','2024-01-02 10:00','utc'),
            '[{"field":"status","before":"awaiting_verification","after":"closed"}]');
    "#).unwrap();
    event(&db, 1, "2024-01-01 10:00", "manual_started", None);
    event(&db, 1, "2024-01-01 10:30", "manual_completed", None);
    let day = store.full_report(&query()).unwrap();
    assert_eq!(
        (day.totals.completed, day.totals.late, day.totals.fixed),
        (1, 1, 0)
    );
    assert_eq!(day.totals.spans.execution_seconds, 1800);
    let report = store
        .full_report(&ReportQuery {
            project_id: Some(1),
            period: Period::Week,
            ..query()
        })
        .unwrap();
    assert_eq!(report.totals.fixed, 1);
    for (uri, count) in [("signoff://task/1", 1), ("signoff://defect/1", 0)] {
        let more = store
            .work_report(&ReportQuery {
                project_id: Some(1),
                period: Period::Week,
                include_markdown: false,
                after: Some(uri.into()),
                ..query()
            })
            .unwrap();
        let more = serde_json::to_value(more).unwrap();
        assert_eq!(more["items"].as_array().unwrap().len(), count);
        if count > 0 {
            assert_eq!(more["items"][0]["resource_uri"], "signoff://defect/1");
        }
    }
    assert!(report.markdown.contains("Orchid") && report.markdown.contains("signoff://defect/1"));
    #[cfg(feature = "mcp")]
    {
        for record in &report.items {
            assert!(
                store
                    .report_source(&record.resource_uri)
                    .unwrap()
                    .contains(&record.title)
            );
        }
        for bad in [
            "file:///etc/hosts",
            "signoff://task/1?dump",
            "signoff://task/0",
            "signoff://defect/2",
        ] {
            assert!(store.report_source(bad).is_err());
        }
    }
}

#[test]
fn paging_keeps_full_totals_and_rejects_invalid_filters() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("board.db")).unwrap();
    let db = store.connect().unwrap();
    for i in 0..=PAGE_SIZE {
        let id = store
            .create(&format!("Task {i}"), "", vec!["check".into()])
            .unwrap()
            .id;
        db.execute(
            "UPDATE task_events SET created_at='2023-12-30T00:00:00.000Z' WHERE task_id=?",
            [id],
        )
        .unwrap();
        event(&db, id, "2024-01-01 10:00", "manual_completed", None);
    }
    let report = store
        .full_report(&ReportQuery {
            page: Some(2),
            ..query()
        })
        .unwrap();
    assert_eq!(
        (report.pages, report.items.len(), report.totals.completed),
        (2, 1, PAGE_SIZE + 1)
    );
    assert_eq!(report.items[0].id, 1);
    let facts = ReportQuery {
        include_markdown: false,
        ..query()
    };
    let first = store.full_report(&facts).unwrap();
    assert!(first.markdown.is_empty());
    assert_eq!(first.totals.completed, report.totals.completed);
    let after = first.items.last().unwrap().resource_uri.clone();
    let more = store
        .work_report(&ReportQuery {
            after: Some(after),
            ..facts
        })
        .unwrap();
    let more = serde_json::to_value(more).unwrap();
    assert_eq!(more, json!({ "items": report.items }));
    assert!(
        store
            .work_report(&ReportQuery {
                after: Some("signoff://task/2".into()),
                ..query()
            })
            .is_err()
    );
    assert!(report.agent_performance.is_empty());
    assert!(
        store
            .full_report(&ReportQuery {
                page: Some(0),
                ..query()
            })
            .is_err()
    );
    assert!(
        store
            .full_report(&ReportQuery {
                date: "2024-02-30".into(),
                ..query()
            })
            .is_err()
    );
    assert!(
        store
            .full_report(&ReportQuery {
                project_id: Some(999),
                ..query()
            })
            .is_err()
    );
}

#[test]
fn reviews_follow_the_submitting_agent_across_claims_projects_and_days() -> Result<()> {
    use crate::{Decision, ProjectDraft, TaskDraft};
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("reviews.db"))?;
    let db = store.connect()?;
    let project = store.create_project(ProjectDraft {
        name: "Demo".into(),
        notes: "## Checks\n- Read `AGENTS.md`\n- Run **tests**".into(),
        ..Default::default()
    })?;
    let create = |project_id| {
        store.create_task(
            TaskDraft {
                title: "Fix".into(),
                description: String::new(),
                criteria: vec!["Check".into()],
            },
            project_id,
            Default::default(),
            None,
            Default::default(),
            Default::default(),
        )
    };
    let task = create(Some(project.id))?;
    let other = create(Some(project.id))?;
    let outside = create(None)?;
    let detail = serde_json::to_value(store.detail(task.id, None)?)?;
    assert_eq!(detail["task"]["project"]["notes"], project.notes);
    db.execute(
        "UPDATE task_events SET created_at='2023-12-27T00:00:00.000Z'",
        [],
    )?;
    let review = |id, agent, start: &str, sent: &str, decided: &str, decision| -> Result<()> {
        let claim = uuid::Uuid::new_v4().to_string();
        store.claim(id, agent, &claim)?;
        let verification = serde_json::from_value(json!({
            "summary":"Checked", "checks":[{"criterion":1,"passed":true,"evidence":"ok"}]
        }))?;
        let submitted =
            store.verify(id, &claim, &uuid::Uuid::new_v4().to_string(), verification)?;
        store.review(
            id,
            submitted.latest_verification_id.unwrap(),
            decision,
            "Review",
        )?;
        db.execute(
            "UPDATE task_events SET created_at=strftime('%Y-%m-%dT%H:%M:%fZ',
                 CASE kind WHEN 'claimed' THEN ?1 WHEN 'agent_verification' THEN ?2 ELSE ?3 END,'utc')
             WHERE task_id=?4 AND (claim_id=?5 OR id=(SELECT max(id) FROM task_events WHERE task_id=?4))",
            (start, sent, decided, id, claim),
        )?;
        Ok(())
    };
    let a = "A|**bot**";
    review(
        task.id,
        a,
        "2023-12-31 23:00",
        "2023-12-31 23:30",
        "2024-01-01 00:10",
        Decision::Return,
    )?;
    review(
        task.id,
        a,
        "2024-01-01 00:20",
        "2024-01-01 00:30",
        "2024-01-01 00:35",
        Decision::Return,
    )?;
    review(
        task.id,
        "B",
        "2024-01-01 00:40",
        "2024-01-01 01:10",
        "2024-01-01 08:00",
        Decision::Approve,
    )?;
    review(
        other.id,
        a,
        "2023-12-31 23:50",
        "2024-01-01 00:05",
        "2024-01-01 08:30",
        Decision::Approve,
    )?;
    review(
        outside.id,
        "Outside",
        "2024-01-01 03:00",
        "2024-01-01 03:30",
        "2024-01-01 04:00",
        Decision::Approve,
    )?;
    // A later failed retest of an approved repair is not a second review.
    event(&db, task.id, "2024-01-02 00:05", "returned", None);
    let scoped = ReportQuery {
        project_id: Some(project.id),
        ..query()
    };
    let day = store.full_report(&scoped)?;
    assert_eq!(day.agent_performance.len(), 2);
    let first = &day.agent_performance[0];
    assert_eq!(first.agent, a);
    assert_eq!(
        (
            first.completed,
            first.approved_rounds,
            first.reviewed_rounds
        ),
        (1, 1, 3)
    );
    assert_eq!(first.pass_rate_pct, Some(33.3));
    assert_eq!(
        (first.returns, first.rework_tasks, first.retest_returns),
        (2, 1, 0)
    );
    assert_eq!(first.average_delivery_seconds, Some(900));
    let second = &day.agent_performance[1];
    assert_eq!(second.agent, "B");
    assert_eq!(second.pass_rate_pct, Some(100.0));
    assert_eq!(second.average_delivery_seconds, Some(1800));
    let continued = store.work_report(&ReportQuery {
        project_id: Some(project.id),
        include_markdown: false,
        after: Some(format!("signoff://task/{}", other.id)),
        ..query()
    })?;
    assert_eq!(day.items.len(), 2);
    assert_eq!(day.items[1].returns, 2);
    assert_eq!(day.items[1].review_note, "Review");
    assert_eq!(
        serde_json::to_value(continued)?,
        json!({ "items": &day.items[1..] })
    );
    assert!(day.markdown.contains(r"A\|\*\*bot\*\*"));
    assert!(day.markdown.contains("33.3% (1/3)"));
    assert_eq!(store.full_report(&query())?.agent_performance.len(), 3);
    let next = store.full_report(&ReportQuery {
        date: "2024-01-02".into(),
        ..scoped
    })?;
    let retest = &next.agent_performance[0];
    assert_eq!(retest.agent, "B");
    assert_eq!(
        (
            retest.returns,
            retest.retest_returns,
            retest.reviewed_rounds
        ),
        (1, 1, 0)
    );
    assert_eq!(
        (retest.pass_rate_pct, retest.average_delivery_seconds),
        (None, None)
    );
    Ok(())
}
