use super::*;
use crate::{ProjectDraft, TaskAction};

fn file(format: Format, text: &str) -> ImportFile {
    ImportFile {
        format,
        text: text.into(),
        destination: Destination::Match,
    }
}

fn preview(store: &Store, file: ImportFile) -> Result<(Vec<PreviewRow>, String)> {
    let Reply::Preview { rows, token } = store.transfer_tasks(Action::Preview { file })? else {
        panic!()
    };
    Ok((rows, token))
}

fn count(store: &Store) -> Result<i64> {
    Ok(store
        .connect()?
        .query_row("SELECT count(*) FROM tasks", [], |row| row.get(0))?)
}

#[test]
fn documented_examples_import_the_same_task() -> Result<()> {
    let expected = [PortableTask {
        title: "Review logs".into(),
        priority: Priority::High,
        tags: vec!["api".into(), "logs".into()],
        criteria: vec!["Check errors".into()],
        ..Default::default()
    }];
    for (doc, heading) in [
        (include_str!("../../docs/data.md"), "## Task file formats"),
        (include_str!("../../docs/data.zh-CN.md"), "## 任务文件格式"),
    ] {
        let examples = doc.split_once(heading).unwrap().1;
        for (language, format) in [
            ("markdown", Format::Markdown),
            ("json", Format::Json),
            ("csv", Format::Csv),
        ] {
            let block = examples.split_once(&format!("```{language}\n")).unwrap().1;
            let text = block.split_once("\n```").unwrap().0;
            assert_eq!(
                formats::parse(format, text)?,
                expected,
                "{heading} {language}"
            );
        }
    }
    Ok(())
}

#[test]
fn portable_formats_round_trip_text_metadata_and_spreadsheet_literals() -> Result<()> {
    let tasks = vec![
        PortableTask {
            title: "=1+1, \"quoted\" 中文".into(),
            project: Some("'Demo".into()),
            description: concat!(
                "@SUM(A1:A2)\n\n## Header\n- [x] body\n",
                "  - criterion: inside\n```rust\nfn main() {}\n```\n"
            )
            .into(),
            criteria: vec!["[test] new\nline".into(), "**verify**".into()],
            priority: Priority::High,
            tags: vec!["[ui]".into(), "测试".into()],
            planned_date: Some("2026-12-11".into()),
            due_date: Some("2026-12-18".into()),
            status: Some(Status::Done),
            archived: true,
            in_inbox: false,
        },
        PortableTask {
            title: "'@already escaped".into(),
            status: Some(Status::Planned),
            in_inbox: true,
            ..Default::default()
        },
    ];
    for format in [Format::Markdown, Format::Json, Format::Csv] {
        let encoded = String::from_utf8(formats::encode(format, &tasks)?).unwrap();
        if matches!(format, Format::Csv) {
            assert!(encoded.contains("'=1+1"));
            assert!(encoded.contains("'@SUM"));
            assert!(encoded.contains("''Demo"));
        }
        assert_eq!(formats::parse(format, &encoded)?, tasks);
    }
    Ok(())
}

#[test]
fn export_scope_and_import_never_copy_lifecycle_or_claim_secrets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("original.db"))?;
    let project = store.create_project(ProjectDraft {
        name: "Project".into(),
        notes: "secret notes".into(),
        ..Default::default()
    })?;
    let task = store.create_task(
        TaskDraft {
            title: "Ship".into(),
            description: "**now**".into(),
            criteria: vec!["pass".into()],
        },
        Some(project.id),
        Default::default(),
        None,
        TaskPlacement {
            priority: Priority::High,
            tags: vec!["UI".into()],
            ..Default::default()
        },
        Default::default(),
    )?;
    let token = uuid::Uuid::new_v4().to_string();
    store.claim(task.id, "Private agent", &token)?;
    let other = store.create("Other", "", vec!["test".into()])?;
    store.advance_task(
        other.id,
        other.edit_revision,
        TaskAction::Cancel {
            reason: "cancel".into(),
            expected_event_id: store
                .detail(other.id, None)?
                .events
                .items
                .first()
                .map(|event| event.id),
        },
    )?;
    assert_eq!(
        export(&store.connect()?, Format::Json, None, false, None)?.count,
        1
    );
    assert_eq!(
        export(&store.connect()?, Format::Json, None, true, None)?.count,
        2
    );
    for (i, format) in [Format::Markdown, Format::Json, Format::Csv]
        .into_iter()
        .enumerate()
    {
        let ExportBatch {
            bytes,
            count: number,
            ..
        } = export(&store.connect()?, format, Some(project.id), true, None)?;
        assert_eq!(number, 1);
        let text = String::from_utf8(bytes).unwrap();
        for secret in ["Private agent", "secret notes", token.as_str()] {
            assert!(!text.contains(secret));
        }
        let new = Store::open(dir.path().join(format!("new{i}.db")))?;
        assert!(preview(&new, file(format, &text)).is_err());
        new.create_project(ProjectDraft {
            name: "Different".into(),
            ..Default::default()
        })?;
        let dst = new.create_project(ProjectDraft {
            name: "project".into(),
            ..Default::default()
        })?;
        let (rows, token) = preview(&new, file(format, &text))?;
        assert_eq!(count(&new)?, 0);
        assert_eq!(rows[0].project.as_deref(), Some("project"));
        let import = || {
            new.transfer_tasks(Action::Import {
                file: file(format, &text),
                token: token.clone(),
            })
        };
        assert!(matches!(
            import()?,
            Reply::Imported {
                count: 1,
                skipped: 0
            }
        ));
        assert!(import().is_err());
        assert_eq!(count(&new)?, 1);
        let saved = new.detail(1, None)?.task;
        assert_eq!(saved.status, Status::Planned);
        assert_eq!(saved.agent, None);
        assert_eq!(saved.project.unwrap().id, dst.id);
        assert_eq!(saved.tags, ["UI"]);
        assert_eq!(saved.priority, Priority::High);
        assert_eq!(saved.criteria, ["pass"]);
    }
    Ok(())
}

#[test]
fn duplicate_preview_checks_board_file_and_changed_project_then_rolls_back_failures() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("check.db"))?;
    store.create("Existing", "original", vec!["pass".into()])?;
    let text = "# Tasks\n- [ ] existing\n* [x] First\n- first\n- [ ] Second";
    let (rows, token) = preview(&store, file(Format::Markdown, text))?;
    assert_eq!(
        rows.iter().map(|r| r.duplicate).collect::<Vec<_>>(),
        [true, false, true, false]
    );
    assert!(
        store
            .transfer_tasks(Action::Import {
                file: file(Format::Markdown, "- altered"),
                token: token.clone()
            })
            .is_err()
    );
    let db = store.connect()?;
    db.execute_batch(
        "CREATE TRIGGER reject_second BEFORE INSERT ON tasks WHEN NEW.title='Second'
        BEGIN SELECT RAISE(ABORT,'rejected'); END;",
    )?;
    let import = || {
        store.transfer_tasks(Action::Import {
            file: file(Format::Markdown, text),
            token: token.clone(),
        })
    };
    assert!(matches!(import(), Err(Error::Database(_))));
    assert_eq!(count(&store)?, 1);
    db.execute_batch("DROP TRIGGER reject_second")?;
    assert!(matches!(
        import()?,
        Reply::Imported {
            count: 2,
            skipped: 2
        }
    ));
    assert_eq!(store.detail(1, None)?.task.description, "original");
    let project = store.create_project(ProjectDraft {
        name: "Demo".into(),
        ..Default::default()
    })?;
    let targeted = || ImportFile {
        destination: Destination::Project(project.id),
        ..file(Format::Csv, "title,project\nexisting,missing")
    };
    let (rows, token) = preview(&store, targeted())?;
    assert!(!rows[0].duplicate);
    db.execute(
        "UPDATE projects SET name='Changed' WHERE id=?",
        [project.id],
    )?;
    assert!(
        store
            .transfer_tasks(Action::Import {
                file: targeted(),
                token
            })
            .is_err()
    );
    assert_eq!(count(&store)?, 3);
    Ok(())
}

#[test]
fn invalid_files_cannot_partially_import() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("invalid.db"))?;
    for (format, text) in [
        (Format::Json, r#"[{"title":"OK"},{"title":""}]"#),
        (Format::Json, r#"[{"title":"no","claim_id":"secret"}]"#),
        (Format::Json, r#"[{"title":"no","tags":["bad,tag"]}]"#),
        (Format::Csv, "title,due_date\nOK,\ninvalid,2026-02-30"),
        (Format::Csv, "title,title\nfirst,last"),
        (Format::Csv, "title,description\nshort"),
        (Format::Markdown, "# no tasks"),
        (Format::Markdown, "- [ ] ok\n  - priority: urgent"),
        (Format::Markdown, "- [ ] ok\nnot a task"),
        (Format::Markdown, &"- task\n".repeat(MAX_ROWS + 1)),
        (Format::Json, &format!("[{}{{}}]", "{},".repeat(MAX_ROWS))),
        (Format::Json, &" ".repeat(MAX_BYTES + 1)),
    ] {
        assert!(
            preview(&store, file(format, text)).is_err(),
            "unexpected valid input"
        );
    }
    assert_eq!(count(&store)?, 0);
    let input = ImportFile {
        destination: Destination::Unassigned,
        ..file(
            Format::Csv,
            "\u{feff}title,project,tags,criteria\r\nnew,missing,\"one,two\",\"A\nB\"",
        )
    };
    let (rows, _) = preview(&store, input)?;
    assert_eq!(rows[0].project, None);
    Ok(())
}

#[test]
fn export_batches_resume_after_the_last_card_without_dropping_or_repeating_titles() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("batches.db"))?;
    let db = store.connect()?;
    db.execute_batch(
        "WITH RECURSIVE series(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM series WHERE n<1001)
         INSERT INTO tasks (title, description, criteria_json, status, created_at, updated_at)
         SELECT 'Task ' || n, '', '[]', 'planned', 'now', 'now' FROM series;",
    )?;
    let first = export(&db, Format::Json, None, false, None)?;
    assert_eq!(first.count, MAX_ROWS);
    assert_eq!(first.next_after_id, Some(1000));
    let last = export(&db, Format::Json, None, false, first.next_after_id)?;
    assert_eq!(last.next_after_id, None);
    assert_eq!(
        formats::parse(Format::Json, std::str::from_utf8(&last.bytes).unwrap())?[0].title,
        "Task 1001"
    );
    db.execute(
        "UPDATE tasks SET description=?1 WHERE id<=200",
        ["\"".repeat(16000)],
    )?;
    let expanded = export(&db, Format::Csv, None, false, None)?;
    assert!(expanded.bytes.len() <= MAX_BYTES);
    assert!(expanded.count < MAX_ROWS);
    assert!(expanded.next_after_id.is_some());
    let all = formats::parse(Format::Csv, std::str::from_utf8(&expanded.bytes).unwrap())?;
    assert_eq!(all.len(), expanded.count);
    let next = export(&db, Format::Csv, None, false, expanded.next_after_id)?;
    assert_eq!(next.count + expanded.count, 1001);
    Ok(())
}
