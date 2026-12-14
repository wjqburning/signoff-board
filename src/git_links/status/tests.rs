use super::*;
use crate::{ProjectDraft, TaskAction, TaskDraft};
use std::{fs, process::Command};
use uuid::Uuid;

fn git(path: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(path)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=unused-hooks",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn worktree_status_tracks_real_checkouts_and_limits_cleanup_reminders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let repo = dir.path().join("repo");
    let feature = dir.path().join("feature directory");
    fs::create_dir(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "--allow-empty", "-qm", "Base"]);
    git(
        &repo,
        &["worktree", "add", "-b", "feature", "../feature directory"],
    );
    let store = Store::open(dir.path().join("test.db"))?;
    let repo_path = repo.to_str().unwrap();
    let project = store.create_project(ProjectDraft {
        name: "Worktrees".into(),
        repository: Some(repo_path.into()),
        ..Default::default()
    })?;
    let create = |title: &str, branch: &str| -> Result<i64> {
        let task = store.create_task(
            TaskDraft {
                title: title.into(),
                description: String::new(),
                criteria: vec!["Check".into()],
            },
            Some(project.id),
            Default::default(),
            None,
            Default::default(),
            Default::default(),
        )?;
        let tree = store
            .git_worktrees(task.id)?
            .items
            .into_iter()
            .find(|tree| tree.branch == branch)
            .unwrap();
        store.link_git(
            task.id,
            task.edit_revision,
            repo_path,
            &tree,
            Some(tree.head.clone()),
        )?;
        Ok(task.id)
    };
    let finish = |id| -> Result<()> {
        let revision = store.detail(id, None)?.task.edit_revision;
        let started = store.advance_task(id, revision, TaskAction::Start)?;
        store.advance_task(id, started.edit_revision, TaskAction::Complete)?;
        Ok(())
    };
    let snapshot = |id| -> Result<WorktreeStatus> {
        let mut page = store.worktree_status(project.id, Some(id), 0)?;
        assert_eq!(page.items.len(), 1);
        Ok(page.items.remove(0))
    };
    let main = create("Main task", "main")?;
    finish(main)?;
    assert!(!snapshot(main)?.retained);
    let page = store.worktree_status(project.id, None, 0)?;
    assert_eq!(page.items.len(), 2);
    assert!(page.items.iter().any(|item| item.tasks.is_empty()));
    let id = create("Feature task", "feature")?;
    finish(id)?;
    let item = snapshot(id)?;
    assert!(item.retained);
    assert!(matches!(
        item.checkout,
        CheckoutState::Present { dirty: false, .. }
    ));
    git(&repo, &["worktree", "lock", "../feature directory"]);
    assert!(!snapshot(id)?.retained);
    git(&repo, &["worktree", "unlock", "../feature directory"]);
    git(&feature, &["checkout", "-qb", "another"]);
    let switched = snapshot(id)?;
    assert!(!switched.retained);
    assert_eq!(switched.tasks[0].branches, ["feature"]);
    assert!(
        matches!(switched.checkout, CheckoutState::Present {branch: Some(name), ..} if name == "another")
    );
    git(&feature, &["checkout", "--detach"]);
    assert!(matches!(
        snapshot(id)?.checkout,
        CheckoutState::Present { branch: None, .. }
    ));
    assert_eq!(store.git_worktrees(id)?.items.len(), 1);
    git(&feature, &["checkout", "feature"]);
    let first = create("First", "feature")?;
    assert!(!snapshot(id)?.retained);
    let second = create("Second", "feature")?;
    git(&feature, &["checkout", "another"]);
    let tree = store
        .git_worktrees(first)?
        .items
        .into_iter()
        .find(|tree| tree.branch == "another")
        .unwrap();
    store.link_git(
        first,
        store.detail(first, None)?.task.edit_revision,
        repo_path,
        &tree,
        Some(tree.head.clone()),
    )?;
    git(&feature, &["checkout", "feature"]);
    let claim = Uuid::new_v4().to_string();
    store.claim(first, "Codex", &claim)?;
    store.claim(second, "Antigravity", &Uuid::new_v4().to_string())?;
    fs::write(feature.join("untracked.txt"), "private")?;
    let busy = snapshot(first)?;
    assert_eq!(busy.active_count, 2);
    assert_eq!(busy.task_count, 3);
    assert_eq!(busy.tasks[0].agent.as_deref(), Some("Codex"));
    assert!(matches!(
        busy.checkout,
        CheckoutState::Present { dirty: true, .. }
    ));
    assert!(!busy.retained);
    assert_eq!(busy.tasks[0].branches, ["another", "feature"]);
    #[cfg(feature = "mcp")]
    check_mcp_status(&store, first, &claim, &busy)?;
    assert!(store.worktree_status(project.id, Some(-1), 0).is_err());

    fs::rename(&feature, dir.path().join("previous"))?;
    assert!(matches!(snapshot(id)?.checkout, CheckoutState::Missing));
    fs::create_dir(&feature)?;
    git(&feature, &["init", "-q", "-b", "feature"]);
    git(&feature, &["commit", "--allow-empty", "-qm", "Unrelated"]);
    assert!(matches!(
        snapshot(id)?.checkout,
        CheckoutState::Unavailable { .. }
    ));
    assert_eq!(store.detail(id, None)?.git_links.len(), 1);
    Ok(())
}

#[cfg(feature = "mcp")]
fn check_mcp_status(store: &Store, id: i64, claim: &str, expected: &WorktreeStatus) -> Result<()> {
    use crate::{GitSession, TaskGit};
    use serde_json::json;

    let request = json!({"task_id":id, "claim_id":claim, "action":{"kind":"worktree_status"}});
    let mut invalid = request.clone();
    invalid["action"]["path"] = json!("/another/path");
    assert!(serde_json::from_value::<TaskGit>(invalid).is_err());
    let session = GitSession::default();
    tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(async {
            let action: TaskGit = serde_json::from_value(request)?;
            let denied = session
                .run(store.clone(), action.clone(), |_| async {
                    Err(Error::Conflict("Declined"))
                })
                .await;
            assert!(matches!(denied, Err(Error::Conflict("Declined"))));
            let approved = session
                .run(store.clone(), action, |prompt| async move {
                    assert!(prompt.contains("linked tasks and agents"));
                    Ok(())
                })
                .await?;
            assert_eq!(
                serde_json::to_value(approved)?,
                json!({
                    "kind":"worktree_status", "items":[expected], "has_more":false
                })
            );
            Ok(())
        })
}

#[test]
fn worktree_status_pages_include_unlinked_directories() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().join("page.db"))?;
    let db = store.connect()?;
    let branches = serde_json::to_string(
        &(0..8)
            .map(|n| (format!("/tree-{n}"), "main"))
            .collect::<BTreeMap<_, _>>(),
    )?;
    let first = usage(&db, "/repo", 1, None, 0, &branches)?;
    assert_eq!(first.len(), PAGE_SIZE + 1);
    let last = usage(&db, "/repo", 1, None, 1, &branches)?;
    assert_eq!(last.len(), 2);
    assert_eq!(last[0].path, first[PAGE_SIZE].path);
    assert!(usage(&db, "/repo", 1, Some(12), 0, &branches)?.is_empty());
    Ok(())
}
