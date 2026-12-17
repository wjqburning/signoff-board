use super::*;

fn setup() -> (tempfile::TempDir, Backups) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("board #1.sqlite3")).unwrap();
    store.create("original", "", vec!["first".into()]).unwrap();
    (dir, Backups::new(store))
}

fn manual(service: &Backups) -> String {
    let BackupReply::Saved { id } = service.run(BackupAction::Create).unwrap() else {
        panic!()
    };
    id
}

fn preview(service: &Backups, id: &str) -> String {
    let BackupReply::Preview { token, .. } = service
        .run(BackupAction::Preview { id: id.to_owned() })
        .unwrap()
    else {
        panic!()
    };
    token
}

#[test]
fn automatic_retention_is_shared_and_only_removes_older_automatic_copies() {
    let (_dir, service) = setup();
    let peer = Backups::new(service.store.clone());
    let id = manual(&service);
    let start = 1_800_000_000_000;
    service.tick(start).unwrap();
    peer.tick(start + DAY_MS - 1).unwrap();
    assert_eq!(service.items().unwrap().len(), 2);
    service
        .run(BackupAction::Automatic { enabled: false })
        .unwrap();
    peer.tick(start + DAY_MS).unwrap();
    assert_eq!(service.items().unwrap().len(), 2);
    peer.run(BackupAction::Automatic { enabled: true }).unwrap();
    for day in 1..=8 {
        service.tick(start + day * DAY_MS).unwrap();
    }
    let items = service.items().unwrap();
    assert_eq!(items.len(), KEEP + 1);
    assert!(service.checked(&id).is_ok());
    assert_eq!(
        items
            .iter()
            .filter(|item| item.kind == "auto")
            .map(|item| item.timestamp)
            .min(),
        Some(start + 2 * DAY_MS)
    );
}

#[test]
fn import_is_staged_and_restore_preserves_evidence_and_saves_a_reversible_copy() {
    let (dir, service) = setup();
    let db = service.store.connect().unwrap();
    db.execute_batch(
        "INSERT INTO mcp_audit(operation,created_at,client,tool,task_id,resource,resource_id,outcome)
            VALUES('test','now','Client','create_task',1,'task',1,'created');
         INSERT INTO task_batch_proposals(agent,request_id,plan_json,decision,task_ids)
            VALUES('Agent','75e99ca3-313a-4d3d-b716-fea844975930',
              json_array(json_object('draft',json_object('title','Task','description','','criteria',json_array('Check')))),
              'accepted','[1]');
         INSERT INTO task_templates(name,description,criteria_json) VALUES('Smoke','test','[]');
         INSERT INTO recurrences VALUES(1,'monthly','2099-01-31',31);
         INSERT INTO task_tags(task_id,name) VALUES(1,'review');
         INSERT INTO defects(title,description,task_id,created_at) VALUES('test','',1,'');
        INSERT INTO attachments(defect_id,name,content) VALUES(1,'proof.log',X'CAFE');",
    )
    .unwrap();
    let commits = serde_json::json!({
        "head": "a".repeat(40),
        "items": [{"sha": "a".repeat(40), "subject": "Fix", "state": "confirmed", "reason": "shared_branch"}]
    });
    db.execute(
        "INSERT INTO task_git_links(task_id,repository,worktree,branch,base_sha,commits_json)
         VALUES(1,'repo','tree','topic',?1,?2)",
        ["b".repeat(40), commits.to_string()],
    )
    .unwrap();
    service
        .store
        .add_task_comment(
            crate::CommentDraft {
                task_id: 1,
                request_id: uuid::Uuid::new_v4().to_string(),
                body: "See log".into(),
                reference: Some(crate::CommentReference::Event(1)),
                files: vec![crate::Upload {
                    name: "trace.log".into(),
                    data: STANDARD.encode(b"trace"),
                }],
            },
            Some("Bot"),
        )
        .unwrap();
    let export = service
        .save_in(dir.path(), "Signoff-Board", now().unwrap())
        .unwrap();
    let path = dir.path().join(export);
    let bytes = fs::read(&path).unwrap();
    // Exercise a partial chunk followed by bounded uploads, even as the schema grows.
    let mut offset = 200;
    db.execute_batch(
        "DELETE FROM task_batch_proposals; DELETE FROM task_git_links; DELETE FROM mcp_audit; DELETE FROM task_templates; DELETE FROM recurrences; DELETE FROM task_comments; DELETE FROM attachments; DELETE FROM task_tags; UPDATE tasks SET title='newer';",
    )
    .unwrap();
    let newer = service
        .store
        .create("second", "", vec!["second".into()])
        .unwrap();
    let BackupReply::Chunk { token } = service
        .run(BackupAction::Import {
            token: None,
            offset: 0,
            data: STANDARD.encode(&bytes[..200]),
            last: false,
            checksum: None,
        })
        .unwrap()
    else {
        panic!()
    };
    let mut token = token;
    let chunk = 256 * 1024;
    while bytes.len() - offset > chunk {
        let BackupReply::Chunk { token: next } = service
            .run(BackupAction::Import {
                token: Some(token),
                offset: offset as u64,
                data: STANDARD.encode(&bytes[offset..offset + chunk]),
                last: false,
                checksum: None,
            })
            .unwrap()
        else {
            panic!()
        };
        token = next;
        offset += chunk;
    }
    let BackupReply::Saved { id } = service
        .run(BackupAction::Import {
            token: Some(token),
            offset: offset as u64,
            data: STANDARD.encode(&bytes[offset..]),
            last: true,
            checksum: Some(checksum(&path).unwrap()),
        })
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(service.store.detail(1, None).unwrap().task.title, "newer");
    let token = preview(&service, &id);
    let BackupReply::Restored { safety } = service
        .run(BackupAction::Restore {
            token: token.clone(),
        })
        .unwrap()
    else {
        panic!()
    };
    assert!(service.run(BackupAction::Restore { token }).is_err());
    let detail = service.store.detail(1, None).unwrap();
    assert_eq!(detail.task.title, "original");
    assert_eq!(serde_json::json!(detail.git_links[0].commits), commits);
    assert_eq!(service.store.task_batch(1).unwrap().task_ids, Some(vec![1]));
    assert_eq!(detail.task.tags, ["review"]);
    assert_eq!(
        service
            .store
            .list_mcp_audit(Some(1), None)
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(detail.recurrence.unwrap().next_on, "2099-01-31");
    assert_eq!(
        service
            .store
            .templates(crate::TemplateAction::List)
            .unwrap()
            .items[0]
            .draft
            .title,
        "Smoke"
    );
    assert!(detail.task.edit_revision > 0);
    assert_eq!(detail.attachments.len(), 1);
    let comment = &detail.comments.items[0];
    assert_eq!(comment.body, "See log");
    assert!(comment.reference.is_some());
    assert_eq!(
        service
            .store
            .read_attachment(comment.attachments[0].id, 5)
            .unwrap()
            .data,
        STANDARD.encode(b"trace")
    );
    assert_eq!(detail.attachments[0].defect_id, Some(1));
    assert_eq!(
        service.store.read_attachment(1, 2).unwrap().data,
        STANDARD.encode([0xca, 0xfe])
    );
    assert!(matches!(
        service.store.detail(newer.id, None),
        Err(Error::NotFound(_))
    ));
    assert!(
        service
            .store
            .create("third", "", vec!["third".into()])
            .unwrap()
            .id
            > newer.id
    );
    let token = preview(&service, &safety);
    service.run(BackupAction::Restore { token }).unwrap();
    assert_eq!(service.store.detail(1, None).unwrap().task.title, "newer");
    assert_eq!(
        service.store.detail(newer.id, None).unwrap().task.title,
        "second"
    );
}

#[test]
fn reject_stale_previews_damaged_snapshots_and_untrusted_paths() {
    let (_dir, service) = setup();
    let id = manual(&service);
    let token = preview(&service, &id);
    service
        .store
        .create("late", "", vec!["later".into()])
        .unwrap();
    assert!(matches!(
        service.run(BackupAction::Restore { token }),
        Err(Error::Conflict(
            "Board data changed. Preview the backup again."
        ))
    ));
    let token = preview(&service, &id);
    fs::write(service.dir.join(&id), b"corrupt").unwrap();
    assert!(service.run(BackupAction::Restore { token }).is_err());
    assert!(
        service
            .run(BackupAction::Preview {
                id: format!("../{id}")
            })
            .is_err()
    );
    assert!(
        service
            .run(BackupAction::Import {
                token: None,
                offset: 0,
                data: STANDARD.encode(b"corrupt"),
                last: true,
                checksum: None
            })
            .is_err()
    );
    assert_eq!(service.items().unwrap().len(), 1);
    assert_eq!(service.store.detail(2, None).unwrap().task.title, "late");
}

#[test]
fn reject_wrong_schema_and_abort_when_safety_copy_fails() {
    let (dir, service) = setup();
    let id = manual(&service);
    let file = service.checked(&id).unwrap();
    let other = dir.path().join("other.db");
    fs::copy(&file, &other).unwrap();
    rusqlite::Connection::open(&other)
        .unwrap()
        .execute_batch("DROP TABLE attachments")
        .unwrap();
    assert!(snapshot::inspect(&service.store, &other).is_err());
    let mut db = service.store.connect().unwrap();
    db.execute("UPDATE tasks SET title='keep me'", []).unwrap();
    let revision = snapshot::revision(&db).unwrap();
    let result = snapshot::restore(&mut db, &file, revision, || {
        Err(Error::Conflict("no space"))
    });
    assert!(matches!(result, Err(Error::Conflict("no space"))));
    assert_eq!(service.store.detail(1, None).unwrap().task.title, "keep me");
}

#[test]
fn interrupted_restore_rolls_back_all_live_changes() {
    let (_dir, service) = setup();
    let id = manual(&service);
    let mut db = service.store.connect().unwrap();
    db.execute_batch(
        "UPDATE tasks SET title='keep me';
         CREATE TEMP TRIGGER reject_restore BEFORE INSERT ON main.task_events
         BEGIN SELECT raise(ABORT, 'interrupted'); END;",
    )
    .unwrap();
    let generation = |db: &rusqlite::Connection| {
        db.query_row("SELECT token FROM board_generation", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap()
    };
    let previous = generation(&db);
    let revision = snapshot::revision(&db).unwrap();
    let result = snapshot::restore(&mut db, &service.checked(&id).unwrap(), revision, || {
        service.create("safety", now()?)
    });
    assert!(matches!(result, Err(Error::Database(_))));
    assert!(
        service
            .items()
            .unwrap()
            .iter()
            .any(|item| item.kind == "safety")
    );
    let detail = service.store.detail(1, None).unwrap();
    assert_eq!(generation(&db), previous);
    assert_eq!(detail.task.title, "keep me");
    assert_eq!(detail.events.items.len(), 1);
}

#[test]
fn imports_reject_live_wal_files_and_checksum_mismatches() {
    let (_dir, service) = setup();
    assert!(snapshot::inspect_import(&service.store, &service.store.path).is_err());
    let id = manual(&service);
    let bytes = fs::read(service.checked(&id).unwrap()).unwrap();
    assert!(
        service
            .run(BackupAction::Import {
                token: None,
                offset: 0,
                data: STANDARD.encode(bytes),
                last: true,
                checksum: Some("0".repeat(64)),
            })
            .is_err()
    );
    assert_eq!(service.items().unwrap().len(), 1);
}

#[test]
fn restore_retains_edits_and_does_not_regenerate_verification_snapshots() {
    let (_dir, service) = setup();
    let store = &service.store;
    let claim = uuid::Uuid::new_v4().to_string();
    store.claim(1, "Agent", &claim).unwrap();
    store
        .verify(
            1,
            &claim,
            &uuid::Uuid::new_v4().to_string(),
            crate::Verification {
                responses: vec![],
                defect_retest: None,
                deliveries: vec![],
                files: vec![],
                commits: vec![],
                tests: vec![],
                summary: "Passed".into(),
                checks: vec![crate::CriterionResult::Individual {
                    criterion: 1,
                    passed: true,
                    evidence: "Checked".into(),
                }],
                references: vec![],
            },
        )
        .unwrap();
    let revision = store.detail(1, None).unwrap().task.edit_revision;
    let updated = store
        .edit_task(
            1,
            revision,
            Some(crate::TaskDraft {
                title: "Edited".into(),
                description: "Updated".into(),
                criteria: vec!["new".into()],
            }),
            None,
            crate::TaskContext::default(),
            Default::default(),
        )
        .unwrap();
    let id = manual(&service);
    store
        .set_today_plan(1, updated.edit_revision, "2026-12-12", true)
        .unwrap();
    let token = preview(&service, &id);
    service.run(BackupAction::Restore { token }).unwrap();
    let detail = store.detail(1, None).unwrap();
    let snapshot = detail
        .events
        .items
        .iter()
        .find_map(|event| event.execution_snapshot.as_ref())
        .unwrap();
    assert_eq!(snapshot.title, "original");
    assert_eq!(snapshot.criteria, ["first"]);
    let event = detail.latest_verification.unwrap();
    assert_eq!(event.verification_brief.unwrap().title, "original");
    assert_eq!(event.verification_criteria.unwrap(), ["first"]);
    let edits = store
        .edit_history(crate::EditTarget::Task(1), None)
        .unwrap();
    assert_eq!(edits.items.len(), 1);
    assert_eq!(edits.items[0].changes[0].after, "Edited");
}

#[cfg(feature = "mcp")]
#[test]
fn restore_expires_pending_codex_drafts_but_keeps_linked_sessions() {
    let (_dir, service) = setup();
    let store = &service.store;
    let prepare = |id| {
        let revision = store.detail(id, None).unwrap().task.edit_revision;
        store.prepare_agent_launch(id, revision).unwrap().launch_id
    };
    let pending = prepare(1);
    crate::agents::start_agent_task(
        store,
        1,
        store.detail(1, None).unwrap().task.edit_revision,
        crate::board_ui::BoardLocale::English,
        crate::agents::LaunchMode::Copy(crate::agents::Client::Codex),
    )
    .unwrap();
    assert_eq!(
        store.agent_status().unwrap().activity[&1].state,
        crate::AgentState::WaitingStart
    );
    let work = store.create("Waiting", "", vec!["Check".into()]).unwrap();
    let claim = uuid::Uuid::new_v4().to_string();
    store.claim(work.id, "Agent", &claim).unwrap();
    store
        .report_progress(
            work.id,
            &claim,
            &uuid::Uuid::new_v4().to_string(),
            "Confirm **staging**",
            crate::ProgressState::WaitingInput,
        )
        .unwrap();
    let other = store.create("Linked", "", vec!["Check".into()]).unwrap();
    let linked = prepare(other.id);
    let thread = uuid::Uuid::new_v4().to_string();
    let session = store
        .link_codex_session(other.id, &linked, &thread)
        .unwrap();
    let token = preview(&service, &manual(&service));
    service.run(BackupAction::Restore { token }).unwrap();
    assert!(matches!(
        store.link_codex_session(1, &pending, &uuid::Uuid::new_v4().to_string()),
        Err(crate::Error::Conflict(_))
    ));
    assert_ne!(pending, prepare(1));
    let status = store.agent_status().unwrap();
    assert!(!status.activity.contains_key(&1));
    assert_eq!(
        status.activity[&work.id].state,
        crate::AgentState::WaitingInput
    );
    let retry = store
        .link_codex_session(other.id, &linked, &thread)
        .unwrap();
    assert_eq!(retry.context.session_url, session.context.session_url);
}

#[cfg(feature = "mcp")]
#[test]
fn restore_keeps_transfer_notes_and_expires_the_recipient_token() -> crate::Result<()> {
    let (_dir, service) = setup();
    let store = &service.store;
    let task = store.detail(1, None)?.task;
    let first = store.prepare_agent_launch(1, task.edit_revision)?;
    let url = "https://example.com/previous";
    store.link_agent_session(1, &first.launch_id, url)?;
    store.claim(1, "Original", &uuid::Uuid::new_v4().to_string())?;
    let detail = store.detail(1, None)?;
    let transfer = serde_json::from_value(serde_json::json!({
        "task_id":1, "expected_revision":detail.task.edit_revision,
        "expected_event_id":detail.events.items[0].id, "claim_event_id":detail.active_claim_event_id,
        "locale":"zh-CN", "mode":{"copy":"cursor"}, "reason":"**Check** the logs"
    }))?;
    crate::agents::transfer_agent_task(store, transfer)?;
    let launch: String = store.connect()?.query_row(
        "SELECT session_launch_id FROM tasks WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    let token = preview(&service, &manual(&service));
    service.run(BackupAction::Restore { token })?;
    let restored = store.detail(1, None)?;
    assert!(!restored.task.requires_launch_id);
    let note = &restored.comments.items[0];
    assert_eq!(note.previous_session_url.as_deref(), Some(url));
    assert!(note.body.contains("**Check** the logs"));
    assert!(
        store
            .claim_with_launch(
                1,
                "Cursor",
                &uuid::Uuid::new_v4().to_string(),
                Some(&launch)
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn restore_replaces_watchlist_and_invalidates_old_editors() -> crate::Result<()> {
    use crate::watchlist::{Relation, Stage, WatchAction, WatchFields, WatchQuery};
    let (_dir, service) = setup();
    let store = &service.store;
    let add = |number| {
        store.update_watchlist(WatchAction::Add {
            url: format!("https://github.com/example/repo/issues/{number}"),
            fields: WatchFields {
                title: "Watch".into(),
                reason: "Personal".into(),
                stage: Stage::Watching,
                relation: Relation::Following,
                priority: crate::Priority::Normal,
            },
        })
    };
    let list = || {
        store.list_watch_items(WatchQuery {
            include_contributions: false,
            page: 1,
            archived: false,
            favorites_only: false,
            focus: None,
            repository: None,
            stage: None,
            relation: None,
            is_pr: None,
            query: None,
        })
    };
    add(1)?;
    let old = list()?.items.remove(0);
    let snapshot = |id| {
        let db = store.connect()?;
        db.execute(
            "INSERT INTO watch_decisions(watch_id,question,acknowledged_at)
             VALUES(?1,'Share sample?','2025-01-01T11:00:00Z')",
            [id],
        )?;
        db.execute(
            "INSERT INTO watch_snapshots(watch_id,title,state,summary,observed_at,agent,checked_at,checked_by,checks,decision_id)
             VALUES(?1,'Upstream','open','**Evidence**',?2,'Scout',?2,'Scout',json_object('maintainer_reply','none'),last_insert_rowid())",
            rusqlite::params![id, "2025-01-01T10:00:00Z"],
        )?;
        Ok::<_, crate::Error>(())
    };
    snapshot(old.id)?;
    store.connect()?.execute(
        "INSERT INTO watch_links(watch_id,task_id) SELECT ?1,id FROM tasks",
        [old.id],
    )?;
    let id = manual(&service);
    store.connect()?.execute("DELETE FROM watch_links", [])?;
    add(2)?;
    snapshot(list()?.items[0].id)?;
    let token = preview(&service, &id);
    service.run(BackupAction::Restore { token })?;
    let restored = list()?;
    assert_eq!(restored.total, 1);
    assert_eq!(restored.items[0].url, old.url);
    assert_eq!(restored.items[0].fields.reason, "Personal");
    assert_eq!(restored.items[0].link_count, 1);
    let snapshots = store.watch_history(crate::watchlist::HistoryQuery {
        watch_id: old.id,
        before_id: None,
        since_id: None,
    })?;
    assert_eq!(snapshots.items.len(), 1);
    assert_eq!(snapshots.items[0].summary, "**Evidence**");
    let entry = serde_json::to_value(&snapshots.items[0])?;
    assert_eq!(entry["checks"]["maintainer_reply"], "none");
    assert_eq!(entry["decision"]["question"], "Share sample?");
    assert_eq!(entry["decision"]["acknowledged_at"], "2025-01-01T11:00:00Z");
    assert_eq!(
        store
            .connect()?
            .query_row("SELECT count(*) FROM pending_watch_decisions", [], |row| {
                row.get::<_, i64>(0)
            })?,
        0
    );
    assert_eq!(
        store
            .connect()?
            .query_row("SELECT count(*) FROM watch_snapshots", [], |r| r
                .get::<_, i64>(0))?,
        1
    );
    assert!(
        store
            .update_watchlist(WatchAction::Archive {
                id: old.id,
                revision: old.revision,
                archived: true,
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn restore_keeps_only_inbox_entries_from_the_snapshot() -> crate::Result<()> {
    let (_dir, service) = setup();
    let store = &service.store;
    let capture = |title: &str| {
        store.create_task(
            crate::TaskDraft {
                title: title.into(),
                description: String::new(),
                criteria: vec![],
            },
            None,
            Default::default(),
            None,
            crate::TaskPlacement {
                status: crate::InitialStatus::Inbox,
                ..Default::default()
            },
            Default::default(),
        )
    };
    let first = capture("Original idea")?;
    let id = manual(&service);
    store.advance_task(first.id, first.edit_revision, crate::TaskAction::Plan)?;
    let second = capture("New idea")?;
    let inbox = || store.list_inbox(None, &Default::default());
    assert_eq!(inbox()?.items[0].id, second.id);
    let token = preview(&service, &id);
    service.run(BackupAction::Restore { token })?;
    let restored = inbox()?;
    assert_eq!(restored.items.len(), 1);
    assert_eq!(restored.items[0].id, first.id);
    assert!(store.detail(first.id, None)?.task.in_inbox);
    Ok(())
}

#[test]
fn restore_replaces_unblock_signals_with_the_snapshot() -> crate::Result<()> {
    let (_dir, service) = setup();
    let store = &service.store;
    let first = store.create("waiting", "", vec!["check".into()])?;
    let blocker = store.create("prerequisite", "", vec!["check".into()])?;
    let link = |action| store.update_dependency(first.id, blocker.id, action);
    link(crate::DependencyAction::Add)?;
    link(crate::DependencyAction::Remove)?;
    let snapshot = manual(&service);
    link(crate::DependencyAction::Add)?;
    let token = preview(&service, &snapshot);
    service.run(BackupAction::Restore { token })?;
    let marker =
        store
            .connect()?
            .query_row("SELECT task_id, blocker_id FROM task_unblocks", [], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?;
    assert_eq!(marker, (first.id, blocker.id));
    Ok(())
}

#[test]
fn restore_keeps_prompt_versions_and_invalidates_old_previews() -> Result<()> {
    let (_dir, service) = setup();
    let db = service.store.connect()?;
    let original: String = db.query_row("SELECT body FROM prompts WHERE id=1", [], |r| r.get(0))?;
    db.execute(
        "UPDATE prompts SET body='new {{task.id}}',version=version+1 WHERE id=1",
        [],
    )?;
    let revision: String =
        db.query_row("SELECT revision FROM prompts WHERE id=1", [], |r| r.get(0))?;
    let backup = manual(&service);
    db.execute(
        "UPDATE prompts SET body='later',version=version+1 WHERE id=1",
        [],
    )?;
    let token = preview(&service, &backup);
    service.run(BackupAction::Restore { token })?;
    let (body, restored, version): (String, String, u32) = db.query_row(
        "SELECT body,revision,version FROM prompts WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!((body.as_str(), version), ("new {{task.id}}", 3));
    assert_ne!(restored, revision);
    let old: String = db.query_row(
        "SELECT body FROM prompt_history WHERE prompt_id=1 AND version=2",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(old, original);
    Ok(())
}
