//! Run with cargo test --locked --lib mcp_performance -- --ignored --nocapture
use crate::{
    Result, Status, Store,
    agents::{
        changes::ChangeCursor,
        resume::{ResumeHistory, ResumeQuery},
    },
};
use rusqlite::{
    Connection,
    trace::{TraceEvent, TraceEventCodes},
};
use serde::Serialize;
use std::{cell::Cell, time::Instant};
use uuid::Uuid;

thread_local! {
    static READS: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(super) fn observe(mut connection: Connection) -> Result<Connection> {
    if READS.get().is_some() {
        connection.trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT,
            Some(|event: TraceEvent<'_>| {
                if let TraceEvent::Stmt(_, sql) = event {
                    let sql = sql.trim_start();
                    if sql.starts_with("SELECT") || sql.starts_with("WITH") {
                        READS.set(READS.get().map(|count| count + 1));
                    }
                }
            }),
        )?;
    }
    Ok(connection)
}

fn counted<T>(read: impl FnOnce() -> Result<T>) -> Result<(T, usize)> {
    READS.set(Some(0));
    let value = read();
    let queries = READS.take().unwrap();
    Ok((value?, queries))
}

#[test]
fn polling_reads_only_changed_streams() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("poll.sqlite3"))?;
    let id = store.create("Task", "", vec!["Check".into()])?.id;
    let (cursor, _) = ChangeCursor::read(&store, &store.connect()?, id, None)?;
    let poll = || counted(|| store.check_task_changes(id, cursor.clone()));
    assert_eq!(poll()?.1, 1);
    store.claim(id, "Agent", &Uuid::new_v4().to_string())?;
    let (changes, reads) = poll()?;
    assert_eq!(reads, 2);
    assert_eq!(
        serde_json::to_value(changes)?["notices"][0]["event"],
        "claimed"
    );
    Ok(())
}

// Trace separately so callbacks don't affect timing. Include JSON serialization
// of both MCP result representations, but exclude stdio and the JSON-RPC envelope.
fn measure<T: Serialize>(name: &str, read: impl Fn() -> Result<T>) -> Result<()> {
    let run = || -> Result<usize> {
        let result = rmcp::model::CallToolResult::structured(serde_json::to_value(read()?)?);
        Ok(serde_json::to_vec(&result)?.len())
    };
    let (bytes, queries) = counted(run)?;
    assert!(queries > 0);
    let mut times = [0; 51];
    for time in &mut times {
        let start = Instant::now();
        let size = run()?;
        *time = start.elapsed().as_micros();
        assert_eq!(size, bytes);
    }
    times.sort_unstable();
    println!(
        "{name}: {bytes} bytes, {queries} reads, median {} us",
        times[times.len() / 2]
    );
    Ok(())
}

#[test]
#[ignore = "manual comparison on a temporary database"]
fn common_reads() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("bench.sqlite3"))?;
    let uuid = || Uuid::new_v4().to_string();
    let create = || {
        store.create(
            "Check CSV export",
            "Export the filtered table.",
            vec!["Check headers".into()],
        )
    };
    for _ in 0..20 {
        create()?;
    }
    let id = create()?.id;
    let claim = uuid();
    store.claim(id, "Agent", &claim)?;
    for n in 1..=12 {
        store.progress(id, &claim, &uuid(), &format!("Checked file {n}"))?;
    }
    let history = ResumeHistory::default();
    let resume = |since| {
        history.read(
            &store,
            ResumeQuery {
                task_id: id,
                claim_id: Some(claim.clone()),
                since,
            },
        )
    };
    let context = serde_json::to_value(resume(None)?)?;
    let since = context["resume_cursor"].as_str().unwrap();
    let cursor: ChangeCursor = serde_json::from_value(context["change_cursor"].clone())?;
    measure("list_tasks", || {
        store.list_board_tasks(Status::Ready, None, &Default::default(), false)
    })?;
    measure("get_task", || store.agent_detail(id))?;
    measure("resume full", || resume(None))?;
    measure("resume unchanged", || resume(Some(since.into())))?;
    measure("changes unchanged", || {
        store.check_task_changes(id, cursor.clone())
    })?;
    store.verify(id, &claim, &uuid(), serde_json::from_value(serde_json::json!({
        "summary":"Export passed", "checks":[{"criterion":1,"passed":true,"evidence":"Matched the expected header"}]
    }))?)?;
    measure("get_task review", || store.agent_detail(id))?;
    measure("get_task compact review", || {
        store.verification_context(id, None)
    })?;
    measure("changes after verification", || {
        store.check_task_changes(id, cursor.clone())
    })?;
    Ok(())
}

#[test]
fn compact_reports_preserve_notices_and_multiline_review() -> Result<()> {
    use crate::{ProgressState, TaskDraft, TaskEditOptions, TaskSchedule};
    use serde_json::{json, to_value};
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("review.db"))?;
    let uuid = || Uuid::new_v4().to_string();
    let criteria = vec!["[test] new\nline".into(), "**verify**".into()];
    let task = store.create("Test", &"a".repeat(8000), criteria.clone())?;
    let id = task.id;
    let claim = uuid();
    let (cursor, _) = ChangeCursor::read(&store, &store.connect()?, id, None)?;
    store.claim(id, "Agent", &claim)?;
    let mut sizes = [0; 2];
    for n in 0..10 {
        let key = uuid();
        let report = || {
            store.report_progress_since(
                id,
                &claim,
                &key,
                "Testing",
                ProgressState::Running,
                (n == 0).then(|| cursor.clone()),
            )
        };
        let full = to_value(report()?)?;
        let compact = to_value(report()?.compact())?;
        assert_eq!(compact["changes"], full["changes"]);
        assert_eq!(compact["edit_revision"], full["edit_revision"]);
        assert!(compact.get("description").is_none());
        if n == 0 {
            assert_eq!(compact["changes"]["notices"][0]["event"], "claimed");
        }
        for (bytes, value) in sizes.iter_mut().zip([full, compact]) {
            *bytes += serde_json::to_vec(&rmcp::model::CallToolResult::structured(value))?.len();
        }
    }
    println!(
        "10 progress receipts: full {} bytes, compact {} bytes",
        sizes[0], sizes[1]
    );
    assert!(sizes[1] < sizes[0]);
    let review = store.verify(id,&claim,&uuid(),serde_json::from_value(json!({
        "summary":"unique round summary", "checks":[{"criteria":[1,2],"outcome":"passed","evidence":"one observation"}]
    }))?)?;
    let updated = store.edit_task(
        id,
        review.edit_revision,
        Some(TaskDraft {
            title: task.title,
            description: task.description,
            criteria: criteria.clone(),
        }),
        None,
        task.context,
        TaskEditOptions {
            schedule: Some(TaskSchedule {
                planned_date: Some(Some("2030-05-15".into())),
                due_date: None,
            }),
            ..Default::default()
        },
    )?;
    assert_eq!(updated.status, Status::InReview);
    assert_eq!(updated.agent, review.agent);
    assert_eq!(
        updated.latest_verification_id,
        review.latest_verification_id
    );
    let compact = to_value(store.verification_context(id, None)?)?;
    assert_eq!(
        compact["latest_verification"]["verification_criteria"],
        json!(criteria)
    );
    assert_eq!(
        compact.to_string().matches("unique round summary").count(),
        1
    );
    assert_eq!(compact.to_string().matches("one observation").count(), 1);
    let before = review.latest_verification_id.unwrap();
    let page = store.earlier_events(id, before)?;
    assert_eq!(
        to_value(page)?,
        to_value(store.detail(id, Some(before))?.events)?
    );
    assert!(store.earlier_events(id + 1, before).is_err());
    Ok(())
}
