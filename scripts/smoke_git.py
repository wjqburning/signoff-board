from contextlib import closing
from mcp_client import timeline
import json
import pathlib
import sqlite3
import subprocess
import sys
import uuid


def git_fixture(root):
    repo = root / "local repo"
    checkout = root / "feature checkout"
    repo.mkdir()

    def git(where, *args):
        return subprocess.check_output(
            ["git", "-c", "user.name=Smoke", "-c", "user.email=test@example.invalid",
             "-c", "commit.gpgsign=false", "-c", f"core.hooksPath={root / 'empty-hooks'}", *args],
            cwd=where, text=True,
        ).strip()

    git(repo, "init", "-q", "-b", "release")
    (repo / "old.txt").write_bytes(b"unchanged content\n")
    (repo / "file.txt").write_bytes(b"old\n")
    git(repo, "add", ".")
    git(repo, "commit", "-qm", "base")
    base = git(repo, "rev-parse", "HEAD")
    git(repo, "worktree", "add", "-q", "-b", "feature/test", str(checkout), "release")
    git(checkout, "mv", "old.txt", "new name.txt")
    (checkout / "file.txt").write_bytes(b"first\nsecond\n")
    (checkout / "image.bin").write_bytes(b"\0\xff")
    git(checkout, "add", ".")
    git(checkout, "commit", "-qm", "task change")
    git(repo, "commit", "--allow-empty", "-qm", "unrelated release change")
    other = git(repo, "rev-parse", "HEAD")
    return git, repo, checkout, base, other



def check_agent_git(call, directory, database):
    git, repo, checkout, base, other = git_fixture(pathlib.Path(directory).resolve())
    quoted_repo = json.dumps(str(repo), ensure_ascii=False)
    head = git(checkout, "rev-parse", "HEAD")
    branch = "feature/test"
    git(repo, "update-ref", "refs/remotes/origin/develop", head)
    project = call("ui_create_project", {
        "name": "Git consent", "repository": str(repo), "default_branch": "release",
        "target_environments": ["dev", "beta"], "environment_branches": {"dev": "origin/develop"},
    })
    yes = {"action": "accept", "content": {"confirm": True}}
    no = {"action": "decline"}
    discover = {"kind": "worktrees"}

    def claim_task(**fields):
        task = call("create_task", {"title": "Git test", "criteria": ["Test"], "request_id": str(uuid.uuid4()),
                                    "placement": {"status": "ready", "priority": "normal"}, **fields})
        claim = {"task_id": task["id"], "claim_id": str(uuid.uuid4())}
        claimed = call("claim_task", {**claim, "agent": "Smoke"})
        return claim, claimed["edit_revision"]

    def authorize(message):
        assert quoted_repo in message and branch in message and "Smoke" in message
        return yes

    plain, _ = claim_task()
    assert call("task_git", {**plain, "action": discover})["kind"] == "skipped"
    claim, rev = claim_task(project_id=project["id"], context={"branch": branch})
    key = {"task_id": claim["task_id"]}
    request = {**claim, "action": discover}
    call("task_git", {**request, "claim_id": str(uuid.uuid4())}, error=True)
    call("task_git", {**request, "action": {**discover, "path": str(repo)}}, error=True)
    call("task_git", request, answer=no, error=True)

    def relocate(path):
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("UPDATE projects SET repository=? WHERE id=?", (str(path), project["id"]))

    def replace_during_consent(message):
        authorize(message)
        relocate(checkout)
        return yes

    call("task_git", request, answer=replace_during_consent, error=True)
    relocate(repo)
    trees = call("task_git", request, answer=authorize)
    assert trees == {"kind": "worktrees", **call("ui_git_worktrees", key)}
    feature_path, = [t["path"] for t in trees["items"] if t["branch"] == branch]
    assert pathlib.Path(feature_path).samefile(checkout)
    link = {"kind": "link", "expected_revision": rev, "branch": branch, "expected_head": head}
    for change in ({"expected_revision": rev + 1}, {"expected_head": base}, {"base_sha": other}):
        call("task_git", {**claim, "action": {**link, **change}}, error=True)
    call("task_git", {**claim, "action": {**link, "base_sha": base}}, answer=no, error=True)
    assert not call("get_task", key)["git_links"]
    linked = call("task_git", {**claim, "action": link})
    record, = call("get_task", key)["git_links"]
    assert linked == {"kind": "linked", "link_id": record["id"], "branch": branch, "base_sha": base}
    call("task_git", {**claim, "action": link}, error=True)
    health = {"git_project_id": project["id"]}
    call("check_board_health", health, error=True, answer=no)
    assert call("check_board_health", health, answer=yes)["findings"] == []

    def relocate_during_check(message):
        assert quoted_repo in message
        relocate(checkout)
        return yes

    call("check_board_health", health, answer=relocate_during_check, error=True)
    stale = call("check_board_health", {})
    assert any(f["code"] == "repository_changed" and f["id"] == record["id"] for f in stale["findings"])
    relocate(repo / "nonexistent")
    assert call("check_board_health", health, answer=yes)["findings"][0]["code"] == "repository_unavailable"
    relocate(repo)
    moved_checkout = checkout.rename(checkout.with_name("moved checkout"))
    try:
        unavailable = call("check_board_health", health, answer=yes)
        assert unavailable["findings"][0]["code"] == "worktree_unavailable"
    finally:
        moved_checkout.rename(checkout)
    query = {**key, "link_id": linked["link_id"]}
    def sync_commits(assignment, link_id):
        data = call("get_task", {"task_id": assignment["task_id"]})
        return {"kind": "sync_commits", "link_id": link_id,
                "expected_revision": data["task"]["edit_revision"]}

    sync = sync_commits(claim, linked["link_id"])
    call("task_git", {**claim, "action": {**sync, "decision": {"sha": head, "linked": True}}}, error=True)
    snapshot = call("task_git", {**claim, "action": sync})
    assert snapshot == {"kind": "commits", "head": head, "items": [
        {"sha": head, "subject": "task change", "state": "automatic"}]}
    call("task_git", {**claim, "action": sync}, error=True)
    repeated = sync_commits(claim, linked["link_id"])
    assert call("task_git", {**claim, "action": repeated}) == snapshot
    info = call("get_task", key)
    assert info["task"]["edit_revision"] == repeated["expected_revision"]
    assert info["git_links"][0]["commits"]["items"] == snapshot["items"]
    assert call("get_resume_context", key)["git_links"] == info["git_links"]
    writes = call("list_mcp_audit", key)["items"]
    assert len([r for r in writes if r["fields"] == ["commits"] and r["outcome"] == "updated"]) == 1
    (checkout / "scratch.log").write_bytes(b"private")
    status = {"kind": "worktree_status"}
    call("task_git", {**claim, "action": {**status, "path": str(checkout)}}, error=True)
    state = call("task_git", {**claim, "action": status})
    assert state == {"kind": "worktree_status", **call("ui_worktree_status", {
        **key, "project_id": project["id"], "page": 0,
    })}
    worktree, = state["items"]
    assert worktree["checkout"]["dirty"] and worktree["tasks"][0]["agent"] == "Smoke"
    assert worktree["active_count"] == 1 and not worktree["retained"]
    summary = {"kind": "summary", "link_id": linked["link_id"]}
    stats = call("task_git", {**claim, "action": summary})
    assert stats["dirty"] and stats == {"kind": "summary", **call("ui_git_summary", query)}
    compare = {"kind": "compare", "link_id": linked["link_id"]}
    result = call("task_git", {**claim, "action": compare})
    assert result == {"kind": "comparison", **call("ui_check_git_delivery", query)}
    assert result["targets"][0]["contains_head"] and result["targets"][1]["kind"] == "unavailable"
    call("task_git", {**claim, "action": {**compare, "verification_id": 9999}}, error=True)
    call("update_project", {"project_id": project["id"], "expected_updated_at": project["updated_at"],
                            "changes": {"notes": "Updated"}}, answer=yes)
    call("task_git", request, answer=authorize)
    active = call("get_task", key)["active_claim_event_id"]
    call("ui_release_claim", {**key, "claim_event_id": active, "reason": "Pause"})
    call("task_git", request, error=True)
    call("task_git", {**claim, "action": repeated}, error=True)
    fresh = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**fresh, "agent": "Smoke"})
    call("task_git", {**fresh, "action": summary}, answer=authorize)
    call("task_git", request, error=True)

    delivery = {"link_id": record["id"], "source_branch": branch, "base_sha": base, "result_sha": head,
                "feature_commits": [head], "push_status": "not_pushed", "dependencies": [], "outstanding_issues": []}
    ci = {"name": "suite", "commit": head, "status": "passed", "url": "https://ci.example.test/build/7"}

    def report_job(job, error=False):
        return call("record_verification", {**fresh, "request_id": str(uuid.uuid4()), "verification": {
            "summary": "Check CI", "checks": [{"criterion": 1, "passed": True, "evidence": "Checked"}],
            "deliveries": [{**delivery, "ci": [job]}]}}, error=error)

    report_job({**ci, "url": "file:///tmp/test"}, error=True)
    report_job({**ci, "commit": head[:8]}, error=True)
    rounds = set()
    for changes, outcome in [({"status": "failed"}, "failed"), ({"status": "pending"}, "blocked"),
                             ({"status": "cancelled"}, "blocked"), ({"status": "unknown"}, "blocked"),
                             ({"commit": other}, "blocked")]:
        attempt = report_job({**ci, **changes})
        assert attempt["status"] == "in_progress"
        rounds.add(attempt["latest_verification_id"])
        assert call("ui_get_task", key)["latest_verification"]["verification_outcome"] == outcome
    assert len(rounds) == 5
    delivery["ci"] = [ci]
    submission = {**fresh, "request_id": str(uuid.uuid4()), "verification": {
        "summary": "Review the committed result", "tests": ["Compared HEAD"], "references": [],
        "checks": [{"criterion": 1, "passed": True, "evidence": "Checked"}], "deliveries": [delivery]}}
    sent = call("record_verification", submission)
    assert sent["status"] == "in_review"
    minimal = {k: v for k, v in delivery.items() if k not in ("dependencies", "outstanding_issues")}
    assert call("record_verification", {**submission, "verification": {
        **submission["verification"], "deliveries": [minimal]}}) == sent
    call("task_git", {**fresh, "action": sync_commits(fresh, linked["link_id"])}, error=True)
    audit = {"kind": "audit", "link_id": record["id"], "verification_id": sent["latest_verification_id"]}
    checked = call("task_git", {**fresh, "action": audit})
    assert checked == {"kind": "audit", **call("ui_audit_verification", {**query, "verification_id": audit["verification_id"]})}
    assert checked["dirty"] and checked["head"] == checked["result_sha"] == head
    assert checked["ci_passing_on_result"] == checked["ci_matching_result"] == checked["reported_ci_runs"] == 1
    earlier = call("task_git", {**fresh, "action": {**audit, "verification_id": attempt["latest_verification_id"]}})
    assert earlier["reported_ci_runs"] == 1 and earlier["ci_matching_result"] == earlier["ci_passing_on_result"] == 0
    call("task_git", {**fresh, "action": {**audit, "verification_id": 9999}}, error=True)
    call("task_git", {**fresh, "action": {**link, "expected_revision": sent["edit_revision"]}}, error=True)

    # A local branch with the same name as an environment still requires confirmation.
    git(repo, "switch", "-q", "-c", "develop")
    target, target_rev = claim_task(project_id=project["id"], context={"branch": "develop"})
    call("task_git", {**target, "action": discover}, answer=yes)
    call("task_git", {**target, "action": {"kind": "link", "expected_revision": target_rev,
         "branch": "develop", "expected_head": other}}, answer=no, error=True)
    assert not call("get_task", {"task_id": target["task_id"]})["git_links"]
    target_link = call("task_git", {**target, "action": {"kind": "link", "expected_revision": target_rev,
                       "branch": "develop", "expected_head": other}}, answer=yes)
    git(repo, "commit", "--allow-empty", "-qm", "environment only")
    checked = call("task_git", {**target, "action": sync_commits(target, target_link["link_id"])})
    environment_commit, = checked["items"]
    assert environment_commit["state"] == "pending" and environment_commit["reason"] == "target_branch"

    # Without an exact task branch, the operator must approve the specific checkout.
    second, rev = claim_task(project_id=project["id"])
    call("task_git", {**second, "action": discover}, answer=yes)
    call("task_git", {**second, "action": summary}, error=True)
    proposal = {**second, "action": {**link, "expected_revision": rev}}
    call("task_git", proposal, answer=no, error=True)

    def moved(message):
        assert json.dumps(feature_path, ensure_ascii=False) in message
        assert base in message and head in message and branch in message
        git(checkout, "commit", "--allow-empty", "-qm", "changed while awaiting approval")
        return yes

    call("task_git", proposal, answer=moved, error=True)
    assert not call("get_task", {"task_id": second["task_id"]})["git_links"]
    proposal["action"]["expected_head"] = git(checkout, "rev-parse", "HEAD")
    assert call("task_git", proposal, answer=yes)["base_sha"] == base
    assert git(checkout, "status", "--porcelain") == "?? scratch.log"
    # A later commit in the same checkout must not change the reported review snapshot.
    snapshot = {**compare, "verification_id": sent["latest_verification_id"]}
    assert call("task_git", {**fresh, "action": snapshot}) == result
    assert call("task_git", {**fresh, "action": compare})["head"] == proposal["action"]["expected_head"]
    moved_head = call("task_git", {**fresh, "action": audit})
    assert moved_head["includes_result"] and moved_head["head"] != head and moved_head["changed_paths"] == 0
    (checkout / "new.txt").write_text("later")
    git(checkout, "add", "new.txt")
    git(checkout, "commit", "-qm", "later file")
    assert call("task_git", {**fresh, "action": audit})["changed_paths"] == 1

    # Shared checkouts need a human decision even with an exact task branch.
    third, rev = claim_task(project_id=project["id"], context={"branch": branch})
    tip = git(checkout, "rev-parse", "HEAD")
    shared = call("task_git", {**third, "action": {**link, "expected_head": tip, "expected_revision": rev}}, answer=yes)
    def refresh():
        return call("task_git", {**third, "action": sync_commits(third, shared["link_id"])})

    pending = refresh()
    assert all(c["state"] == "pending" and c["reason"] == "shared_branch" for c in pending["items"])
    def decide(sha, include, expected_head=tip, error=False):
        action = {**sync_commits(third, shared["link_id"]), "kind": "sync_git_commits",
                  "task_id": third["task_id"], "decision": {"head": expected_head, "sha": sha, "linked": include}}
        call("ui_plan", {"action": action}, error=error)

    decide(base, True, error=True)
    decide(head, False)
    decide(tip, True)
    git(checkout, "merge", "--no-ff", "-qm", "sync release", "release")
    decide(tip, False, error=True)
    states = {c["sha"]: c["state"] for c in refresh()["items"]}
    assert states[head] == "excluded" and states[tip] == "confirmed"
    assert states[git(checkout, "rev-parse", "HEAD")] == "pending"
    assert other not in states and base not in states
    assert call("get_task", key)["latest_verification"]["id"] == sent["latest_verification_id"]
    # An exact feature branch can still contain imported history.
    git(repo, "switch", "-q", "-c", "feature/sync", base)
    separate, rev = claim_task(project_id=project["id"], context={"branch": "feature/sync"})
    direct = call("task_git", {**separate, "action": {"kind": "link", "expected_revision": rev,
                  "branch": "feature/sync", "expected_head": base}}, answer=yes)
    git(repo, "merge", "--ff-only", "-q", "release")
    git(repo, "commit", "--allow-empty", "-qm", "actual feature")
    git(repo, "merge", "--no-ff", "-qm", "merge environment", "develop")
    mixed = call("task_git", {**separate, "action": sync_commits(separate, direct["link_id"])})
    merge, feature, imported = mixed["items"]
    assert merge["reason"] == "merge" and merge["state"] == "pending"
    assert feature["state"] == "automatic"
    assert imported["reason"] == "imported" and imported["state"] == "pending"

    # A checkout switch must not replace the last good snapshot or advance its revision.
    current = sync_commits(separate, direct["link_id"])
    git(repo, "switch", "-q", "develop")
    call("task_git", {**separate, "action": current}, error=True)
    unchanged = call("get_task", {"task_id": separate["task_id"]})
    assert unchanged["task"]["edit_revision"] == current["expected_revision"]
    assert {"kind": "commits", **unchanged["git_links"][0]["commits"]} == mixed
    changed = call("check_board_health", health, answer=yes)
    assert any(f["code"] == "branch_changed" and f["id"] == direct["link_id"] for f in changed["findings"])
    git(repo, "branch", "-D", "feature/sync")
    missing = call("check_board_health", health, answer=yes)
    assert any(f["code"] == "branch_missing" and f["id"] == direct["link_id"] for f in missing["findings"])
    assert git(repo, "branch", "--show-current") == "develop"



def check_git_links(call, tools, directory):
    for name in ("ui_git_worktrees", "ui_worktree_status", "ui_git_summary", "ui_check_git_delivery"):
        assert tools[name]["_meta"]["ui"]["visibility"] == ["app"]
    inputs = tools["ui_check_git_delivery"]["inputSchema"]["properties"]["payload"]["contentSchema"]
    assert inputs["additionalProperties"] is False
    assert set(inputs["properties"]) == {"task_id", "link_id", "verification_id"}
    root = pathlib.Path(directory).resolve()
    git, repo, checkout, base, other = git_fixture(root)
    draft = {"name": "Git links", "notes": "Initial", "repository": str(repo), "default_branch": "release"}
    call("ui_create_project", {**draft, "target_environments": ["dev", "DEV"]}, error=True)
    for invalid in ({"prod": "main"}, {"dev": "-bad"}, {"dev": "bad..name"}, {"dev": " "}):
        call("ui_create_project", {**draft, "target_environments": ["dev"], "environment_branches": invalid}, error=True)
    branches = {"dev": "origin/develop", "beta": "integration/beta"}
    project = call("ui_create_project", {**draft, "target_environments": ["dev", "beta"], "environment_branches": branches})
    assert project["environment_branches"] == branches
    scope = {"project_id": project["id"]}
    project = call("update_project", {**scope, "expected_updated_at": project["updated_at"], "changes": {"notes": "Keep"}})
    assert project["environment_branches"] == branches
    project = call("update_project", {**scope, "expected_updated_at": project["updated_at"],
                                      "changes": {"target_environments": ["dev"]}})
    assert project["environment_branches"] == {"dev": "origin/develop"}
    call("ui_update_project", {**scope, **draft, "expected_updated_at": project["updated_at"], "target_environments": ["dev", "beta", "release"],
                               "environment_branches": branches})
    assert call("get_project", scope)["project"]["environment_branches"] == branches
    task = call("ui_create_task", {**scope, "title": "Git handoff", "description": "", "criteria": ["Check"]})
    # Without form elicitation a configured project path cannot grant local access.
    probe = call("ui_create_task", {**scope, "title": "Consent", "description": "", "criteria": ["Check"]})
    claim = {"task_id": probe["id"], "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Smoke"})
    call("task_git", {**claim, "action": {"kind": "worktrees"}}, error=True)
    assert task["project"]["target_environments"] == ["dev", "beta", "release"]
    assert task["project"]["environment_branches"] == branches
    key = {"task_id": task["id"]}

    def detail():
        return call("get_task", key)

    def link(tree, sha, revision, error=False):
        return call("ui_plan", {"action": {**key, "kind": "link_git", "expected_revision": revision,
                    "repository": str(repo), "worktree": tree, "base_sha": sha}}, error=error)

    initial = call("ui_git_worktrees", key)["items"]
    trees = {tree["branch"]: tree for tree in initial}
    feature = trees["feature/test"]
    assert pathlib.Path(feature["path"]).samefile(checkout)
    rev = task["edit_revision"]
    link({**feature, "head": base}, None, rev, error=True)
    link(feature, other, rev, error=True)
    link(feature, "bad", rev, error=True)
    link(trees["release"], None, rev, error=True)
    assert detail()["git_links"] == []
    link(feature, None, rev)
    link(trees["release"], base, rev, error=True)
    current = detail()
    first, = current["git_links"]
    assert first["base_sha"] == base and first["branch"] == "feature/test"
    rev = current["task"]["edit_revision"]
    link(feature, None, rev, error=True)
    link(trees["release"], base, rev)
    updated = call("ui_get_task", key)
    assert len(updated["git_links"]) == 2
    query = {**key, "link_id": first["id"]}
    assert updated["worktree_shortcuts"] == (sys.platform == "darwin")
    summary = call("ui_git_summary", query)
    assert summary == {
        "head": feature["head"], "commits": 1, "files": 3, "insertions": 2, "deletions": 1,
        "binary_files": 1, "dirty": False,
        "diff_command": f"git diff --no-ext-diff --no-textconv --find-renames {base} {feature['head']} --",
    }, summary
    release = call("ui_git_summary", {**key, "link_id": updated["git_links"][1]["id"]})
    assert release["head"] == other and release["commits"] == 1 and not release["files"]
    call("ui_git_summary", {**query, "task_id": task["id"] + 1}, error=True)
    scratch = checkout / "scratch.log"
    scratch.write_bytes(b"untracked")
    assert call("ui_git_summary", query) == {**summary, "dirty": True}
    check_git_detection(call, git, repo, query, base, feature["head"], other)
    scratch.unlink()
    (checkout / "file.txt").write_bytes(b"unstaged\n")
    assert call("ui_git_summary", query) == {**summary, "dirty": True}
    git(checkout, "add", "file.txt")
    assert call("ui_git_summary", query) == {**summary, "dirty": True}
    git(checkout, "restore", "--staged", "--worktree", "file.txt")
    assert call("ui_git_summary", query) == summary
    assert call("ui_get_task", key)["task"]["edit_revision"] == updated["task"]["edit_revision"]

    opening = {**query, "kind": "open_worktree", "app": "openidea", "expected_head": feature["head"]}
    call("ui_plan", {"action": {**opening, "expected_head": base}}, error=True)
    git(checkout, "switch", "-q", "-c", "another")
    call("ui_git_summary", query, error=True)
    call("ui_check_git_delivery", query, error=True)
    call("ui_plan", {"action": opening}, error=True)
    call("ui_plan", {"action": {**opening, "expected_head": None}}, error=True)
    git(checkout, "switch", "-q", "feature/test")
    moved = checkout.rename(root / "moved")
    try:
        call("ui_git_summary", query, error=True)
        call("ui_plan", {"action": opening}, error=True)
    finally:
        moved.rename(checkout)
    assert call("ui_git_summary", query) == summary
    for tool in ("link_delivery_review", "set_delivery_environment", "record_delivery_report", "patch_delivery_environments"):
        assert tools[tool].get("_meta", {}).get("ui") is None
    check_deliveries(call, key, updated["git_links"], feature["head"], other)
    call("ui_plan", {"action": {**key, "kind": "unlink_git", "link_id": first["id"],
                               "expected_revision": updated["task"]["edit_revision"]}})
    call("ui_git_summary", query, error=True)
    call("ui_check_git_delivery", query, error=True)
    remaining, = detail()["git_links"]
    assert remaining["branch"] == "release"
    assert detail()["latest_verification"]["verification"]["deliveries"][0]["link_id"] == first["id"]
    assert call("ui_git_worktrees", key)["items"] == initial
    assert not git(checkout, "status", "--porcelain")
    # The scratch database must restore the exact rounds even without the original link.
    before = call("ui_get_task", {**key, "verification_pages": 1})
    backup = call("ui_backup", {"action": {"kind": "create"}})
    preview = call("ui_backup", {"action": {"kind": "preview", "id": backup["id"]}})
    call("ui_backup", {"action": {"kind": "restore", "token": preview["token"]}})
    restored = call("ui_get_task", {**key, "verification_pages": 1})
    assert restored["task"]["project"]["environment_branches"] == before["task"]["project"]["environment_branches"]
    for field in ("latest_verification", "earlier_verifications"):
        assert restored[field] == before[field]



def check_git_detection(call, git, repo, query, base, head, other):
    def check():
        return call("ui_check_git_delivery", {**query, "verification_id": None})

    call("ui_check_git_delivery", {**query, "task_id": query["task_id"] + 1}, error=True)
    git(repo, "update-ref", "refs/remotes/origin/develop", head)
    git(repo, "branch", "integration/beta", other)
    result = check()
    assert result["base_sha"] == base and result["head"] == head
    # The rename touches two paths. The untracked scratch file is excluded.
    assert result["commits"] == 1 and result["files"] == 4
    dev, beta, release = result["targets"]
    assert dev["contains_head"] and dev["included"] == 1 and dev["differing_files"] == 0
    assert beta["target_sha"] == other and not beta["contains_head"]
    assert beta["included"] == beta["equivalent"] == 0 and beta["differing_files"] == 4
    assert release["kind"] == "unavailable" and release["branch"] is None

    # Reproduce the same patch on a different parent, then a revert on the original.
    equivalent = git(repo, "commit-tree", f"{head}^{{tree}}", "-p", other, "-m", "backport")
    git(repo, "update-ref", "refs/heads/integration/beta", equivalent)
    beta = check()["targets"][1]
    assert not beta["contains_head"] and beta["included"] == 0
    assert beta["equivalent"] == 1 and beta["differing_files"] == 0
    reverted = git(repo, "commit-tree", f"{base}^{{tree}}", "-p", head, "-m", "undo")
    git(repo, "update-ref", "refs/heads/integration/beta", reverted)
    git(repo, "branch", "origin/develop", other)
    dev, beta, _ = check()["targets"]
    assert dev["kind"] == "unavailable" and "Ambiguous" in dev["reason"]
    assert beta["contains_head"] and beta["differing_files"] == 4
    git(repo, "update-ref", "-d", "refs/heads/origin/develop", other)



def check_deliveries(call, key, links, head, release_head):
    first, second = links
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Smoke"})
    report = {
        "link_id": first["id"], "source_branch": first["branch"], "base_sha": first["base_sha"],
        "result_sha": head, "suggested_target": "release", "feature_commits": [head],
        "push_status": "not_pushed", "dependencies": ["Run `migration`"], "outstanding_issues": ["**CI** pending"],
    }
    release = {
        **report, "link_id": second["id"], "source_branch": second["branch"], "result_sha": release_head,
        "suggested_target": "main", "feature_commits": [], "push_status": "unknown",
        "review_url": "https://github.com/example/repo/pull/12",
    }
    verification = {"summary": "Delivery", "checks": [{"criterion": 1, "passed": True, "evidence": "Observed"}],
                    "tests": ["file check passed"], "references": [], "deliveries": [report, release]}
    request = {**claim, "request_id": str(uuid.uuid4()), "verification": verification}
    for invalid in ({"link_id": second["id"]}, {"source_branch": "wrong"}, {"base_sha": release_head},
                    {"feature_commits": [head, head]}, {"result_sha": "short"}, {"result_sha": "0" * len(head)},
                    {"review_url": "file:///tmp/test"}, {"dependencies": [" "]}, {"feature_commits": [first["base_sha"]]}):
        call("record_verification", {**request, "verification": {**verification, "deliveries": [{**report, **invalid}]}}, error=True)
    call("record_verification", {**request, "verification": {**verification, "deliveries": [report, report]}}, error=True)
    assert call("get_task", key)["task"].get("latest_verification_id") is None

    failed = call("record_verification", {**request, "request_id": str(uuid.uuid4()), "verification": {
        **verification, "checks": [{"criterion": 1, "passed": False, "evidence": "First failure"}]}})
    assert failed["status"] == "in_progress"
    sent = call("record_verification", request)
    assert sent["status"] == "in_review"
    round_id = sent["latest_verification_id"]
    url = "https://codeup.aliyun.com/example/repo/merge_requests/3"
    link = {**claim, "verification_id": round_id, "link_id": first["id"], "review_url": url}
    for invalid in ({"verification_id": failed["latest_verification_id"]}, {"claim_id": str(uuid.uuid4())},
                    {"review_url": "javascript:alert(1)"}, {"link_id": -1}, {"link_id": second["id"]}):
        call("link_delivery_review", {**link, **invalid}, error=True)
    assert call("get_task", key)["latest_verification"]["verification"] == verification
    for _ in range(2):
        assert call("link_delivery_review", link)["review_url"] == url
    call("link_delivery_review", {**link, "review_url": release["review_url"]}, error=True)
    assert call("record_verification", request)["latest_verification_id"] == round_id
    call("record_verification", {**request, "verification": {**verification, "deliveries": [release]}}, error=True)
    # A direct dev deployment and a beta merge have independent baselines and lifecycles.
    dev = {"source_branch": first["branch"], "target_base_sha": first["base_sha"],
           "review_url": None, "merge_sha": None, "push_status": "pushed", "merge_status": "not_merged",
           "deployment_status": "deployed"}
    update = {**key, "verification_id": round_id, "link_id": first["id"], "environment": "dev",
              "expected_revision": 0, "state": dev}

    def report_target(change, claim_id=claim["claim_id"], error=False):
        return call("set_delivery_environment", {"claim_id": claim_id, "update": change}, error=error)

    for invalid in ({"environment": "unconfigured"}, {"link_id": -1}, {"task_id": 0},
                    {"verification_id": failed["latest_verification_id"]}, {"expected_revision": 1}):
        report_target({**update, **invalid}, error=True)
    report_target(update, str(uuid.uuid4()), error=True)
    for invalid in ({"target_base_sha": "short"}, {"target_base_sha": "0" * len(head)}, {"merge_sha": head},
                    {"review_url": "file:///tmp/test"}, {"source_branch": "-bad"}, {"target_branch": "bad..name"}):
        report_target({**update, "state": {**dev, **invalid}}, error=True)
    saved = report_target(update)
    assert saved["state"] == {**dev, "target_branch": "origin/develop"} and saved["revision"] == 1 and saved["actor"] == "Smoke"
    assert report_target(update) == saved
    # An observed rollback is a note, not a command or an edit to deployment status.
    observation = {**claim, "verification_id": round_id, "report": {
        "request_id": str(uuid.uuid4()), "kind": "rollback", "link_id": first["id"],
        "environment": "dev", "expected_revision": 1, "rollback_sha": release_head,
        "markdown": "**Rolled back** · feature still in history. <script>alert(1)</script>"}}

    def record(value, error=False):
        return call("record_delivery_report", value, error=error)

    for invalid in ({"claim_id": str(uuid.uuid4())}, {"verification_id": failed["latest_verification_id"]},
                    {"task_id": 0}, {"execute": True}):
        record({**observation, **invalid}, error=True)
    for invalid in ({"kind": "dependencies"}, {"rollback_sha": head}, {"rollback_sha": "short"},
                    {"markdown": " "}, {"expected_revision": 0}, {"link_id": -1}, {"environment": "absent"},
                    {"request_id": "bad"}, {"command": "not supported"}):
        record({**observation, "report": {**observation["report"], **invalid}}, error=True)
    rollback = record(observation)
    assert rollback["actor"] == "Smoke" and rollback["target_base_sha"] == first["base_sha"]
    assert rollback["target_branch"] == "origin/develop" and rollback["created_at"]
    assert record(observation) == rollback
    record({**observation, "report": {**observation["report"], "markdown": "overwrite"}}, error=True)
    evidence = {**claim, "verification_id": round_id, "report": {"request_id": str(uuid.uuid4()),
        "kind": "dependencies", "link_id": first["id"], "environment": "beta", "markdown": "Missing `migration`"}}
    dependency = record(evidence)
    assert dependency["target_base_sha"] is None
    current = call("get_task", key)["latest_verification"]
    assert current["delivery_reports"] == [rollback, dependency]
    assert "delivery_reminders" not in current
    card = call("show_card", {"card": {"kind": "review", "id": key["task_id"]}})["summary"]
    assert card["delivery_reports"] == [rollback, dependency]
    rendered = call("ui_get_task", key)["latest_verification"]["delivery_reports"][0]["report"]["markdown"]
    assert "<strong>Rolled back</strong>" in rendered and "<script>" not in rendered
    project = call("get_task", key)["task"]["project"]
    changed = {"dev": "origin/new-dev", "beta": "integration/beta"}
    # Hosts without forms cannot confirm a configuration change affecting an existing task.
    call("update_project", {"project_id": project["id"], "expected_updated_at": project["updated_at"],
                            "changes": {"environment_branches": changed}}, error=True)
    assert call("get_project", {"project_id": project["id"]})["project"] == project
    call("ui_update_project", {"project_id": project["id"], "expected_updated_at": project["updated_at"], "environment_branches": changed,
         **{key: project[key] for key in ("name", "repository", "default_branch", "notes", "target_environments")}})
    assert call("get_task", key)["latest_verification"]["delivery_environments"] == [saved]
    beta = {**dev, "source_branch": "adapt/beta", "target_branch": "beta", "target_base_sha": head,
            "review_url": release["review_url"], "merge_status": "merged", "merge_sha": release_head,
            "deployment_status": "not_deployed"}
    beta_update = {**update, "environment": "beta", "state": beta}
    merged = report_target(beta_update)
    assert merged["state"] == beta and merged["revision"] == 1
    reminder, = call("get_task", key)["latest_verification"]["delivery_reminders"]
    assert reminder == {"link_id": first["id"], "kind": "dependencies", "environment": "beta", "verification_id": round_id}
    assert record(evidence) == dependency
    updated_evidence = {**evidence, "report": {**evidence["report"], "request_id": str(uuid.uuid4()),
                                               "markdown": "Dependency now checked"}}
    record(updated_evidence, error=True)
    updated_evidence["report"]["expected_revision"] = 1
    followup = record(updated_evidence)
    assert "delivery_reminders" not in call("get_task", key)["latest_verification"]
    assert followup["target_base_sha"] == head
    # Only a recorded baseline change should invalidate this observation, never an MR link edit.
    refreshed = report_target({**beta_update, "expected_revision": 1, "state": {
        **beta, "target_base_sha": first["base_sha"]}})
    assert refreshed["revision"] == 2
    assert call("get_task", key)["latest_verification"]["delivery_reminders"] == [reminder]
    assert record(updated_evidence) == followup
    final_observation = record({**updated_evidence, "report": {**updated_evidence["report"],
        "request_id": str(uuid.uuid4()), "expected_revision": 2, "markdown": "Rechecked against updated target"}})
    assert final_observation["target_base_sha"] == first["base_sha"]
    other_branch = report_target({**update, "link_id": second["id"], "state": {**dev, "source_branch": second["branch"]}})
    assert other_branch["revision"] == 1 and other_branch["state"]["target_branch"] == "origin/new-dev"
    corrected = {**saved["state"], "review_url": url}
    manual = {**update, "expected_revision": 1, "state": corrected}
    call("ui_plan", {"action": {"kind": "set_delivery_environment", "update": manual}})
    report_target(update, error=True)
    call("ui_plan", {"action": {"kind": "set_delivery_environment", "update": update}}, error=True)
    assert call("record_verification", request)["latest_verification_id"] == round_id
    records = call("get_task", key)["latest_verification"]["delivery_environments"]
    human, *others = records
    assert human["state"] == corrected and human["revision"] == 2 and human["actor"] == "Human"
    assert others == [refreshed, other_branch]
    assert "delivery_reminders" not in call("get_task", key)["latest_verification"]
    detection = {**key, "link_id": first["id"], "verification_id": round_id}
    snapshot = call("ui_check_git_delivery", detection)
    assert snapshot["head"] == head and snapshot["commits"] == 1
    dev_check, beta_check, _ = snapshot["targets"]
    assert dev_check["branch"] == "origin/develop" and dev_check["contains_head"]
    assert beta_check["branch"] == "beta" and beta_check["kind"] == "unavailable"
    assert call("ui_check_git_delivery", {**key, "link_id": first["id"]})["targets"][0]["branch"] == "origin/new-dev"
    linked = [{**report, "review_url": url}, release]
    rendered_notes = None
    for tool in ("get_task", "ui_get_task"):
        detail = call(tool, key)
        latest_round = detail["latest_verification"]
        if tool == "ui_get_task":
            rendered_notes = latest_round["delivery_notes_html"][str(first["id"])]
        else:
            assert "delivery_notes_html" not in latest_round
        assert latest_round["verification"]["deliveries"] == linked
        assert detail["latest_verification"]["delivery_environments"] == records
        assert detail["task"]["status"] == "in_review" and not detail["task"]["context"]["pr_url"]
        assert [e["id"] for e in timeline(detail) if e["kind"] == "agent_verification"] == [
            round_id, failed["latest_verification_id"]]
    assert rendered_notes is not None
    assert "<code>migration</code>" in rendered_notes["dependencies"][0]
    assert "<strong>CI</strong>" in rendered_notes["outstanding_issues"][0]
    call("ui_review_task", {**key, "verification_id": round_id, "decision": "return", "note": "Please retry"})
    call("link_delivery_review", link, error=True)
    report_target(beta_update, error=True)
    record(observation, error=True)
    retry = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**retry, "agent": "Second"})
    call("link_delivery_review", {**link, **retry}, error=True)
    report_target(beta_update, retry["claim_id"], error=True)
    latest = call("record_verification", {**retry, "request_id": str(uuid.uuid4()),
        "verification": {**verification, "deliveries": [report]}})
    history = call("ui_verification_history", {**key, "before_event_id": latest["latest_verification_id"]})["items"]
    call("ui_check_git_delivery", detection, error=True)
    assert [r["report"]["request_id"] for r in history[0]["delivery_reports"]] == [
        r["report"]["request_id"] for r in [rollback, dependency, followup, final_observation]]
    record({**observation, **retry}, error=True)
    new_round = call("get_task", key)["latest_verification"]
    assert not new_round.get("delivery_reports")
    assert {r["kind"] for r in new_round["delivery_reminders"]} == {"rollback", "dependencies"}
    branch_report = {**retry, "verification_id": latest["latest_verification_id"],
                     "report": {"kind": "dependencies", "link_id": first["id"], "request_id": str(uuid.uuid4()),
                                "markdown": "Branch-wide dependency review"}}
    branch_record = record(branch_report)
    assert branch_record["actor"] == "Second" and branch_record["target_branch"] is None
    # A branch-wide report cannot clear a reminder for a specific environment.
    assert call("get_task", key)["latest_verification"]["delivery_reminders"] == new_round["delivery_reminders"]
    assert history[0]["delivery_environments"] == records
    assert history[0]["delivery_notes_html"][str(first["id"])] == rendered_notes
    assert history[0]["delivery_environments"][0]["state"]["target_branch"] == "origin/develop"
    assert "delivery_environments" not in call("get_task", key)["latest_verification"]
    assert [event["verification"]["deliveries"] for event in history] == [linked, [report, release]]
    assert call("get_task", key)["latest_verification"]["verification"]["deliveries"] == [report]
    check_environment_patches(call, retry, latest["latest_verification_id"], first, head)



def check_environment_patches(call, claim, verification_id, link, head):
    key = {"task_id": claim["task_id"]}
    scope = {**key, "verification_id": verification_id, "link_id": link["id"]}
    request = {**scope, **claim, "request_id": str(uuid.uuid4())}
    dev = {"environment": "dev", "expected_revision": 0, "changes": {"push_status": "pushed"},
           "evidence": "**Observed** `git push` <script>alert(1)</script>"}
    beta = {"environment": "beta", "expected_revision": 0, "changes": {
        "merge_status": "merged", "merge_sha": head, "target_base_sha": link["base_sha"]}}
    bad = {"environment": "release", "expected_revision": 0, "changes": {"push_status": "bad"}}

    def latest(tool="get_task"):
        return call(tool, key)["latest_verification"]

    def patch(rows, statuses, **overrides):
        results = call("patch_delivery_environments", {**request, "updates": rows, **overrides})["results"]
        assert [r["index"] for r in results] == list(range(len(rows)))
        assert [r["status"] for r in results] == statuses, results
        return results

    for invalid in [{"claim_id": str(uuid.uuid4())}, {"verification_id": -1}, {"link_id": -1},
                    {"updates": []}, {"updates": [dev] * 33}, {"request_id": "invalid"}]:
        call("patch_delivery_environments", {**request, "updates": [dev], **invalid}, error=True)
    patch([dev, dev], ["rejected", "rejected"])
    for invalid in ({"changes": {}}, {"environment": "other"}, {"changes": {"push_status": None}},
                    {"changes": {"target_base_sha": "notasha"}}, {"changes": {"unexpected": True}},
                    {"changes": {"review_url": "file:///test"}}, {"evidence": "  "}):
        patch([{**dev, **invalid}], ["rejected"])
    assert "environment_observations" not in latest()
    patch([dev, bad, beta], ["applied", "rejected", "applied"])
    rows = call("list_mcp_audit", key)["items"]
    mixed = [row for row in rows if row["operation"] == rows[0]["operation"]]
    assert {row["outcome"] for row in mixed} == {"updated", "failed"}
    assert any(row["resource_id"] == verification_id and "delivery_environments" in row["fields"]
               for row in mixed)
    assert "Observed" not in json.dumps(mixed) and request["claim_id"] not in json.dumps(mixed)
    current = latest()
    a, b = current["delivery_environments"]
    assert a["state"]["source_branch"] == link["branch"] and a["state"]["target_branch"] == "origin/new-dev"
    assert a["state"]["target_base_sha"] is None and a["state"]["deployment_status"] == "unknown"
    assert b["state"]["merge_sha"] == head
    observation, second = current["environment_observations"]
    assert observation["agent"] == "Second" and observation["update"] == dev
    assert observation["revision"] == 1 and observation["created_at"] and second["update"] == beta
    rendered = latest("ui_get_task")["environment_observations"][0]["update"]["evidence"]
    assert "<strong>Observed</strong>" in rendered and "<script>" not in rendered
    note = {"link_id": link["id"], "environment": "dev", "kind": "dependencies",
            "request_id": str(uuid.uuid4()), "expected_revision": 1, "markdown": "Baseline unavailable"}
    assert call("record_delivery_report", {**claim, "verification_id": verification_id,
                                           "report": note})["target_base_sha"] is None
    manual = {**a["state"], "source_branch": "adapt/dev", "review_url": "https://example.org/review/77"}
    call("ui_plan", {"action": {"kind": "set_delivery_environment", "update": {
        **scope, "environment": "dev", "expected_revision": 1, "state": manual}}})
    fixed = {**bad, "changes": {"deployment_status": "deployed"}}
    patch([dev, fixed, beta], ["replayed", "applied", "replayed"])
    patch([{**dev, "evidence": "Changed"}], ["rejected"])
    after = latest()
    assert len(after["environment_observations"]) == 3
    assert after["delivery_environments"][0]["state"] == manual
    assert after["delivery_environments"][0]["actor"] == "Human"
    request["request_id"] = str(uuid.uuid4())
    stale = {**dev, "expected_revision": 1, "changes": {"deployment_status": "deployed"}}
    push = {**beta, "expected_revision": 1, "changes": {"push_status": "pushed"}}
    conflicts = patch([stale, push], ["conflict", "applied"])
    assert conflicts[0]["current_revision"] == 2
    patch([{**stale, "expected_revision": 2}], ["applied"])
    a, b, _ = latest()["delivery_environments"]
    assert a["state"] == {**manual, "deployment_status": "deployed"} and a["revision"] == 3
    assert b["state"] == {**current["delivery_environments"][1]["state"], "push_status": "pushed"}
    request["request_id"] = str(uuid.uuid4())
    unmerge = {**beta, "expected_revision": 2, "changes": {"merge_status": "not_merged"}}
    patch([unmerge], ["rejected"])
    unmerge["changes"].update(merge_sha=None, target_base_sha=None)
    same = {**stale, "expected_revision": 3}
    patch([unmerge, same], ["applied", "unchanged"])
    patch([same, unmerge], ["replayed", "replayed"])
    a, b, _ = latest()["delivery_environments"]
    assert b["state"]["merge_sha"] is None and b["state"]["target_base_sha"] is None
    assert a["revision"] == 3 and len(latest()["environment_observations"]) == 7
