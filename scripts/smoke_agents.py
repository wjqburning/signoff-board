from contextlib import closing
from mcp_client import timeline
import json
import sqlite3
import uuid


def check_inbox(call):
    def capture(title):
        return {"title": title, "request_id": str(uuid.uuid4()), "placement": {"status": "inbox"}}

    def inbox():
        return call("ui_board_snapshot", {"scope": "inbox"})

    project = call("ui_create_project", {"name": "Inbox test"})
    original = capture("Collect an idea")
    call("create_task", {**original, "project_id": project["id"]}, error=True)
    call("create_task", {**original, "placement": {"status": "inbox", "due_date": "2028-01-01"}}, error=True)
    task = call("create_task", original)
    key = {"task_id": task["id"]}
    assert task["in_inbox"] and task["status"] == "planned" and task["priority"] == "normal"
    assert call("create_task", original) == task
    assert call("global_search", {"query": task["title"]})["items"][0]["in_inbox"]
    assert inbox()["pending"]["inbox"] == 1
    assert call("ui_dashboard_snapshot", {"date": "2028-01-01"})["inbox_count"] == 1
    assert inbox()["lanes"][0]["page"] == call("list_inbox", {})
    assert task["id"] not in [r["id"] for r in call("list_tasks", {"status": "planned"})["items"]]
    call("claim_task", {**key, "agent": "Codex", "claim_id": str(uuid.uuid4())}, error=True)
    edit = {**key, "expected_revision": task["edit_revision"]}
    tagged = call("edit_task", {**edit, "changes": {"tags": ["idea"]}})
    assert tagged["in_inbox"]
    assert call("list_inbox", {"filters": {"tag": "idea", "query": "Collect"}})["items"][0]["id"] == task["id"]
    call("ui_advance_task", {**edit, "action": "plan"}, error=True)
    filed = call("edit_task", {**key, "expected_revision": tagged["edit_revision"],
                               "changes": {"project_id": project["id"]}})
    assert not filed["in_inbox"] and filed["status"] == "planned"
    assert call("create_task", original) == filed
    assert call("list_tasks", {"status": "planned", "filters": {"project_id": project["id"]}})["items"][0]["id"] == task["id"]
    assert inbox()["pending"]["inbox"] == 0
    for field in ("planned_date", "due_date"):
        item = call("create_task", capture(field))
        scheduled = call("edit_task", {"task_id": item["id"], "expected_revision": item["edit_revision"],
                                      "changes": {"schedule": {field: "2028-01-01"}}})
        assert not scheduled["in_inbox"] and scheduled[field] == "2028-01-01"
    for action in ("plan", "start"):
        item = call("create_task", capture(action))
        moved = call("ui_advance_task", {"task_id": item["id"], "expected_revision": item["edit_revision"], "action": action})
        assert not moved["in_inbox"]
    assert not call("list_inbox", {})["items"]
    ids = [call("create_task", capture(f"Page {i}"))["id"] for i in range(51)]
    first = call("list_inbox", {})
    assert first["next_before_id"] == ids[1]
    second = call("list_inbox", {"before_id": first["next_before_id"]})
    assert [item["id"] for item in first["items"] + second["items"]] == ids[::-1]
    assert inbox()["lanes"][0]["page"] == first



def check_agent_transfer(call, database):
    task = call("ui_create_task", {"title": "Transfer", "description": "Keep the original", "criteria": ["Check"],
                                   "placement": {"status": "ready", "priority": "normal"}})
    key = {"task_id": task["id"]}
    def detail():
        return call("get_task", key)

    def launch_id():
        with closing(sqlite3.connect(database)) as db:
            return db.execute("SELECT session_launch_id FROM tasks WHERE id=?", (task["id"],)).fetchone()[0]

    def transfer_input():
        data = detail()
        return {"transfer": {**key, "expected_revision": data["task"]["edit_revision"],
                "claim_event_id": data.get("active_claim_event_id"), "expected_event_id": timeline(data)[0]["id"],
                "reason": "Continue **testing**", "locale": "en", "mode": {"copy": "cursor"}}}

    call("ui_start_agent_task", {**key, "expected_revision": task["edit_revision"], "mode": {"copy": "codex"}})
    first = launch_id()
    session = call("link_codex_session", {**key, "launch_id": first, "thread_id": str(uuid.uuid4())})
    original = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**original, "agent": "Codex", "launch_id": first})
    call("record_verification", {**original, "request_id": str(uuid.uuid4()), "verification": {
        "summary": "Initial results", "checks": [{"criterion": 1, "passed": False, "evidence": "Retry later"}]}})
    stale = transfer_input()
    call("update_progress", {**original, "request_id": str(uuid.uuid4()), "note": "Phase one"})
    call("ui_transfer_agent_task", stale, error=True)
    request = transfer_input()
    for field in ("expected_revision", "claim_event_id"):
        call("ui_transfer_agent_task", {"transfer": {**request["transfer"], field: -1}}, error=True)
    assert not detail()["comments"]["items"] and detail()["task"]["agent"] == "Codex"
    # The entire transfer must roll back if the reservation cannot be saved.
    with closing(sqlite3.connect(database)) as db, db:
        db.execute("CREATE TRIGGER deny_transfer BEFORE INSERT ON pending_agent_launches "
                   "BEGIN SELECT RAISE(ABORT, 'simulate failure'); END")
    call("ui_transfer_agent_task", request, error=True)
    with closing(sqlite3.connect(database)) as db, db:
        db.execute("DROP TRIGGER deny_transfer")
    assert not detail()["comments"]["items"] and detail()["task"]["agent"] == "Codex"
    assert detail()["events"]["items"][0]["note"] == "Phase one"
    result = call("ui_transfer_agent_task", request)
    second = launch_id()
    assert second != first and second in result["handoff"]["prompt"]
    call("ui_transfer_agent_task", request, error=True)
    data = detail()
    assert data["task"]["requires_launch_id"] and data["task"]["status"] == "ready"
    assert not data["task"]["context"].get("session_url") and data["agent_activity"]["agent"] == "Cursor"
    assert data["latest_verification"]["verification"]["summary"] == "Initial results"
    note, = data["comments"]["items"]
    assert note["previous_session_url"] == session["context"]["session_url"] and "**testing**" in note["body"]
    assert note["reference"]["excerpt"] == "Phase one"
    resume = call("get_resume_context", key)
    assert resume["next_step"] == "follow_handoff"
    assert resume["recent_comments"]["items"][0]["previous_session_url"] == note["previous_session_url"]
    assert resume["latest_verification"]["unmet_criteria"] == [1]
    assert resume["latest_verification"]["outcome"] == "failed"
    assert resume["latest_progress"]["note"] == "Phase one"
    assert not resume["latest_progress"]["from_current_claim"]
    assert second not in json.dumps(resume) and original["claim_id"] not in json.dumps(resume)
    call("get_resume_context", original, error=True)
    assert all(item["id"] != task["id"] for item in call("list_tasks", {"status": "ready"})["items"])
    visible = call("list_tasks", {"status": "ready", "include_blocked": True})["items"]
    assert any(item["id"] == task["id"] and item["requires_launch_id"] for item in visible)
    call("ui_start_agent_task", {**key, "expected_revision": result["revision"], "mode": {"copy": "other"}}, error=True)
    call("update_progress", {**original, "request_id": str(uuid.uuid4()), "note": "Late"}, error=True)
    call("link_codex_session", {**key, "launch_id": first, "thread_id": str(uuid.uuid4())}, error=True)
    next_claim = {**key, "agent": "Antigravity", "claim_id": str(uuid.uuid4())}
    call("claim_task", next_claim, error=True)
    call("claim_task", {**next_claim, "launch_id": first}, error=True)
    again = transfer_input()
    again["transfer"]["mode"] = {"open": "antigravity"}
    fallback = call("ui_transfer_agent_task", again)
    third = launch_id()
    assert fallback["open_error"] and third in fallback["handoff"]["prompt"] and third != second
    call("claim_task", {**next_claim, "launch_id": second}, error=True)
    call("link_agent_session", {**key, "launch_id": third, "session_url": "https://example.com/new"})
    claimed = call("claim_task", {**next_claim, "launch_id": third})
    assert claimed == call("claim_task", {**next_claim, "launch_id": third})
    audit = call("list_mcp_audit", key)["items"]
    assert audit[0]["tool"] == "claim_task" and audit[0]["agent"] == "Antigravity"
    assert audit[1]["tool"] == "link_agent_session" and "session_url" in audit[1]["fields"]
    assert any(row["tool"] == "claim_task" and row["outcome"] == "failed" for row in audit)
    assert not any(row["tool"].startswith("ui_") for row in audit)
    for private in (first, second, third, original["claim_id"], next_claim["claim_id"],
                    "Phase one", "https://example.com/new", "Initial results"):
        assert private not in json.dumps(audit)
    assert not claimed["requires_launch_id"] and claimed["context"]["session_url"] == "https://example.com/new"
    call("get_resume_context", original, error=True)
    resume = call("get_resume_context", {**key, "claim_id": next_claim["claim_id"]})
    assert resume["next_step"] == "continue_claim" and not resume["latest_progress"]["from_current_claim"]
    call("update_progress", {**original, "request_id": str(uuid.uuid4()), "note": "Old writer"}, error=True)
    call("update_progress", {**key, "claim_id": next_claim["claim_id"], "request_id": str(uuid.uuid4()), "note": "Resumed"})
    assert detail()["agent_activity"]["note"] == "Resumed"



def check_progress_checklist(call):
    task = call("ui_create_task", {"title": "Steps", "description": "- [ ] Scope", "criteria": ["Check"]})
    key = {"task_id": task["id"]}
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Smoke"})

    def update(note):
        call("update_progress", {**claim, "request_id": str(uuid.uuid4()), "note": note})

    def read(**params):
        return call("ui_get_task", {**key, **params})

    def counted(detail):
        return [event["id"] for event in detail["events"]["items"] if "checklist" in event]

    update("- [x] Earlier")
    update("进度 👋" * 60 + "\n\n- Group\n  - [X] Parent\n    - [x] Done\n    - [ ] **Keyboard**\n"
           "  - [ ] Pending\n    - [x] Skip\n\n> [!WARNING]\n> - [ ] Quoted\n\n```md\n- [x] Example\n```")
    call("ui_add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": "- [ ] Comment"})
    current = read()
    latest = current["events"]["items"][0]
    assert counted(current) == [latest["id"]]
    assert not counted(read(before_event_id=latest["id"]))
    checklist = latest["checklist"]
    assert checklist["completed"] == 3 and checklist["total"] == 5
    filtered = checklist["unfinished_html"]
    assert all(word in filtered for word in ("Group", "Parent", "<strong>Keyboard</strong>", "Pending"))
    assert not any(word in filtered for word in ("Done", "Skip", "Earlier", "Quoted", "Example", "Comment"))
    assert filtered.count('<input disabled=""') == 3
    assert "Quoted" in latest["note"] and "Example" in latest["note"]
    assert "checklist" not in call("get_task", key)["events"]["items"][0]
    update("No checklist now. `- [ ] sample`")
    assert not counted(read())
    update("- [x] Complete")
    done = read()
    assert done["events"]["items"][0]["checklist"] == {"completed": 1, "total": 1, "unfinished_html": ""}
    assert done["task"]["status"] == "in_progress"
    call("ui_release_claim", {**key, "claim_event_id": done["active_claim_event_id"], "reason": "Switch"})
    assert not counted(read())
    claim["claim_id"] = str(uuid.uuid4())
    call("claim_task", {**claim, "agent": "Smoke"})
    assert not counted(read())
    update("- [ ] New claim")
    latest = read()["events"]["items"][0]
    assert latest["checklist"]["total"] == 1 and latest["checklist"]["completed"] == 0
    call("record_verification", {**claim, "request_id": str(uuid.uuid4()), "verification": {
        "summary": "- [ ] Evidence", "checks": [{"criterion": 1, "passed": True, "evidence": "Checked"}]}})
    assert not counted(read())


def check_agent_status(call, show, database):
    task = call("ui_create_task", {"title": "Status signals", "description": "", "criteria": ["Check"],
                                    "placement": {"status": "ready", "priority": "normal"}})
    key = {"task_id": task["id"]}
    launch = {**key, "expected_revision": task["edit_revision"]}

    def activity():
        return call("get_task", key)["agent_activity"]

    def pending(kind):
        queue = call("ui_dashboard_snapshot", {"date": "2028-02-29", "pages": {"view": "queue", "queue": {"kind": kind}}})["queue"]
        return [item for item in queue["items"] if item["id"] == task["id"]]

    def age(event_id):
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("UPDATE task_events SET created_at=datetime('now','-1 hour') WHERE id=?", (event_id,))

    call("ui_start_agent_task", {**launch, "mode": {"open": "other"}}, error=True)
    assert activity() is None
    call("ui_start_agent_task", {**launch, "mode": {"copy": "cursor"}})
    waiting = activity()
    assert waiting["state"] == "waiting_start" and waiting["event_id"] is None and waiting["agent"] == "Cursor"
    assert call("get_resume_context", key)["next_step"] == "follow_handoff"
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Smoke"})
    assert activity()["state"] == "running"
    update = {**claim, "request_id": str(uuid.uuid4()), "note": "**Review** staging"}
    before = call("ui_board_revision", {})
    call("get_resume_context", {**key, "claim_id": "invalid"}, error=True)
    call("get_resume_context", {**key, "claim_id": str(uuid.uuid4())}, error=True)
    call("get_resume_context", {**key, "agent": "Smoke"}, error=True)
    context = call("get_resume_context", key)
    assert context["next_step"] == "request_transfer_or_use_original_claim"
    assert "claim_id" not in context and claim["claim_id"] not in json.dumps(context)
    assert call("get_resume_context", claim)["next_step"] == "continue_claim"
    assert call("ui_board_revision", {}) == before
    call("update_progress", {**update, "state": "offline"}, error=True)
    call("update_progress", {**update, "status": "blocked"}, error=True)
    call("update_progress", {**update, "state": "failed", "note": " "}, error=True)
    call("update_progress", {**update, "state": "blocked", "claim_id": str(uuid.uuid4())}, error=True)
    previous = None
    for state in ("waiting_input", "blocked", "failed"):
        report = {**update, "request_id": str(uuid.uuid4()), "state": state}
        sent = call("update_progress", report)
        assert call("update_progress", report) == sent
        call("update_progress", {**report, "state": "running"}, error=True)
        current = activity()
        assert current["state"] == state and current["quiet_at"] is None
        resume = call("get_resume_context", claim)
        assert resume["next_step"] == {"waiting_input": "await_input", "blocked": "check_blocker",
                                       "failed": "investigate_failure"}[state]
        assert resume["latest_progress"]["from_current_claim"]
        assert resume["latest_progress"]["note"] == update["note"]
        assert show("task", id=task["id"])["agent_activity"] == current
        event = call("ui_get_task", key)["events"]["items"][0]
        assert event["progress_state"] == state and "<strong>Review</strong>" in event["note"]
        age(current["event_id"])
        assert activity()["state"] == state
        item, = pending(state)
        assert item["decision_key"] == current["decision_key"] and item["attention"]
        if previous:
            assert not pending(previous)
        previous = state
    call("update_progress", update)
    assert not pending("failed")
    current = activity()
    assert current["state"] == "running" and current["quiet_at"]
    running = call("get_resume_context", claim)
    age(current["event_id"])
    quiet = activity()
    assert quiet["state"] == "unknown" and quiet["note"] == current["note"]
    assert quiet["decision_key"] is None
    assert call("get_resume_context", claim)["next_step"] == "check_existing_work"
    quiet_delta = call("get_resume_context", {**claim, "since": running["resume_cursor"]})
    assert quiet_delta["changes"]["agent_activity"]["state"] == "unknown"
    assert quiet_delta["next_step"] == "check_existing_work" and "task" not in quiet_delta["changes"]
    call("update_progress", {**update, "state": "running", "request_id": str(uuid.uuid4())})
    assert activity()["state"] == "running"
    call("record_verification", {**claim, "request_id": str(uuid.uuid4()), "verification": {
        "summary": "Verified", "checks": [{"criterion": 1, "passed": True, "evidence": "Passed"}]}})
    assert activity()["state"] == "in_review"
    assert call("get_resume_context", key)["next_step"] == "await_human_review"
    for body in ["first", "second", "third", "进" * 501]:
        call("ui_add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": body})
    previews = call("get_resume_context", key)["recent_comments"]
    assert [r["body"] for r in previews["items"]] == ["进" * 500, "third", "second"]
    assert previews["items"][0]["truncated"] and not previews["items"][1]["truncated"]
    assert previews["next_before_id"] == previews["items"][-1]["id"]



def check_task_changes(call):
    def ready():
        task = call("ui_create_task", {"title": "Change signals", "description": "", "criteria": ["Check"],
                                       "placement": {"status": "ready", "priority": "normal"}})
        return {"task_id": task["id"]}

    key, other = ready(), ready()
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Watcher"})
    context = call("get_resume_context", claim)
    cursor = context["change_cursor"]
    assert not {"latest_progress", "latest_verification", "latest_release", "latest_return",
                "requirements_change"} & context.keys()
    since = {**claim, "since": context["resume_cursor"]}
    quiet = call("get_resume_context", since)
    assert quiet == {"changes": {}, "has_more": False, "next_step": "continue_claim",
                     "resume_cursor": context["resume_cursor"]}
    assert len(json.dumps(quiet)) < len(json.dumps(context)) / 4
    assert call("get_resume_context", {**key, "since": since["since"]})["next_step"] == "request_transfer_or_use_original_claim"
    call("get_resume_context", {**other, "since": since["since"]}, error=True)
    call("get_resume_context", {**key, "since": "expired"}, error=True)
    call("get_resume_context", {**since, "claim_id": str(uuid.uuid4())}, error=True)
    request = {**key, "since": cursor}
    call("check_task_changes", {**other, "since": cursor}, error=True)
    foreign = call("get_resume_context", other)["change_cursor"]
    for invalid in (0, foreign["event_id"]):
        call("check_task_changes", {**key, "since": {**cursor, "event_id": invalid}}, error=True)
    call("check_task_changes", {**key, "since": {**cursor, "board": "wrong board"}}, error=True)
    bad = {**cursor, "event_id": 999999999}
    update = {**claim, "request_id": str(uuid.uuid4()), "note": "In progress"}
    call("update_progress", {**update, "since": bad}, error=True)
    assert call("get_resume_context", claim)["change_cursor"] == cursor
    assert "changes" not in call("update_progress", update)
    progress = call("get_resume_context", since)
    assert progress["changes"]["latest_progress"]["note"] == update["note"]
    assert "description" not in progress["changes"].get("task", {})
    assert claim["claim_id"] not in json.dumps(progress)
    call("ui_add_task_comment", {**other, "request_id": str(uuid.uuid4()), "body": "Other task"})
    for i in range(11):
        call("update_progress", {**claim, "request_id": str(uuid.uuid4()), "note": f"Step {i}"})
    progress_only = call("check_task_changes", request)
    assert progress_only["notices"] == [] and not progress_only["has_more"]
    assert progress_only["change_cursor"] == call("get_resume_context", claim)["change_cursor"]

    for i in range(11):
        call("ui_add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": f"**Question** {i}"})
    call("ui_release_claim", {**key, "claim_event_id": context["active_claim_event_id"], "reason": "Transfer"})
    call("update_progress", {**update, "since": cursor}, error=True)
    revision = call("ui_board_revision", {})
    call("get_resume_context", since, error=True)
    first_delta = call("get_resume_context", {**key, "since": progress["resume_cursor"]})
    assert first_delta["has_more"] and first_delta["changes"]["latest_release"]["note"] == "Transfer"
    assert first_delta["changes"]["task"]["status"] == "ready"
    assert first_delta["changes"]["latest_progress"]["from_current_claim"] is False
    assert first_delta == call("get_resume_context", {**key, "since": progress["resume_cursor"]})
    first = call("check_task_changes", request)
    assert first == call("check_task_changes", request)
    assert first == call("get_task", {**request, "compact": True})["changes"]
    call("get_task", {**request, "compact": True, "before_event_id": 1}, error=True)
    call("get_task", {**request, "compact": True, "since": bad}, error=True)
    call("get_task", {**request, "compact": True, **other}, error=True)
    call("get_task", request, error=True)
    assert first["has_more"] and first["status"] == "ready"
    assert first["notices"][-1]["event"] == "released"
    assert first["notices"][-1]["action"] == "recheck_assignment"
    assert claim["claim_id"] not in json.dumps(first)
    assert call("ui_board_revision", {}) == revision
    call("add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": "Follow-up", "agent": "Reviewer"})
    second = call("check_task_changes", {**key, "since": first["change_cursor"]})
    assert not second["has_more"] and second["notices"][-1]["actor"] == "Reviewer"
    last_delta = call("get_resume_context", {**key, "since": first_delta["resume_cursor"]})
    assert not last_delta["has_more"] and set(last_delta["changes"]) == {"new_comments"}
    previews = first_delta["changes"]["new_comments"] + last_delta["changes"]["new_comments"]
    assert [c["body"] for c in previews] == [f"**Question** {i}" for i in range(11)] + ["Follow-up"]
    assert call("get_resume_context", {**key, "since": last_delta["resume_cursor"]})["changes"] == {}
    comments = first["notices"][:-1] + second["notices"]
    assert all(n["action"] == "review_comment_and_reply_if_needed" for n in comments)
    assert [n["preview"] for n in comments] == [f"Question {i}" for i in range(11)] + ["Follow-up"]
    assert call("check_task_changes", {**key, "since": second["change_cursor"]})["notices"] == []



def check_review_receipts(call):
    task = call("ui_create_task", {"title": "Review receipt", "description": "X" * 8000, "criteria": ["Check"],
                                   "placement": {"status": "ready", "priority": "normal"}})
    key = {"task_id": task["id"]}

    def comment(body):
        call("ui_add_task_comment", {**key, "body": body, "request_id": str(uuid.uuid4())})

    def claim(detail):
        owner = {**key, "claim_id": str(uuid.uuid4())}
        args = {**owner, "agent": "Watcher", "compact": True, "expected_revision": detail["task"]["edit_revision"]}
        call("claim_task", {**args, "expected_revision": args["expected_revision"] + 1}, error=True)
        receipt = call("claim_task", args)
        assert receipt == call("claim_task", args)
        assert receipt["next_step"] == "continue_claim" and "description" not in receipt
        assert receipt["claim_event_id"] == call("get_task", key)["active_claim_event_id"]
        assert owner["claim_id"] not in json.dumps(receipt)
        return owner

    detail = call("get_task", key)
    comment("Before claim")
    owner = claim(detail)
    progress = call("update_progress", {**owner, "compact": True, "request_id": str(uuid.uuid4()),
                                        "since": detail["change_cursor"], "note": "Checked"})
    assert progress["changes"]["notices"][0]["preview"] == "Before claim"
    comment("Before review")
    recheck = call("get_task", {**key, "compact": True, "since": progress["changes"]["change_cursor"]})
    assert recheck["changes"]["notices"][0]["preview"] == "Before review"
    assert not recheck["changes"]["has_more"] and "comments" not in recheck
    report = {"summary": "Checked", "checks": [{"criteria": [1], "outcome": "passed", "evidence": "Confirmed"}]}
    submit = {**owner, "request_id": str(uuid.uuid4()), "compact": True, "verification": report}
    cursor = recheck["changes"]["change_cursor"]
    call("record_verification", {**submit, "since": {**cursor, "board": "different"}}, error=True)
    comment("Between recheck and submission")
    call("record_verification", {**submit, "since": cursor}, error=True)
    unchanged = call("get_task", key)
    assert unchanged["task"]["status"] == "in_progress" and unchanged["latest_verification"] is None
    changes = call("check_task_changes", {**key, "since": cursor})
    assert [n["preview"] for n in changes["notices"]] == ["Between recheck and submission"]
    submit["since"] = changes["change_cursor"]
    receipt = call("record_verification", submit)
    assert receipt["next_step"] == "await_human_review" and receipt["unanswered_items"] == []
    assert receipt["verification_id"] == receipt["latest_verification_id"] and "description" not in receipt
    assert call("ui_get_task", key)["comments_since_verification"] == 0
    for i in range(12):
        comment(f"After review {i}")
    assert call("record_verification", submit) == receipt
    current = call("ui_get_task", key)
    assert current["comments_since_verification"] == 12
    assert "last_comment_id" not in current["latest_verification"]["verification_brief"]
    assert len(current["comments"]["items"]) == 10
    assert call("claim_task", {**owner, "agent": "Watcher", "compact": True})["next_step"] == "await_human_review"
    assert call("show_card", {"card": {"kind": "review", "id": task["id"]}})["summary"]["comments_since_verification"] == 12
    call("ui_review_task", {**key, "verification_id": receipt["verification_id"], "decision": "return",
                            "note": "Repeat after restart"})
    second = claim(call("get_task", key))
    failed = {**second, "request_id": str(uuid.uuid4()), "compact": True, "verification": {
        "summary": "Retry", "checks": [{"criteria": [1], "outcome": "failed", "evidence": "Missing"}]}}
    attempt = call("record_verification", failed)
    assert attempt["next_step"] == "continue_claim" and attempt["unanswered_items"] == [1]
    retry = {**second, "request_id": str(uuid.uuid4()), "compact": True, "verification": report}
    result = call("record_verification", retry)
    assert result["unanswered_items"] == [1] and result["status"] == "in_review"
    assert call("record_verification", {**retry, "compact": False})["unanswered_items"] == [1]
    older = call("record_verification", failed)
    assert older["verification_id"] == attempt["verification_id"] != result["verification_id"]
    assert older["latest_verification_id"] == result["verification_id"]
    assert call("ui_get_task", key)["comments_since_verification"] == 0
    call("ui_review_task", {**key, "verification_id": result["verification_id"], "decision": "approve", "note": "OK"})
    assert call("record_verification", retry)["next_step"] == "closed"
    assert call("claim_task", {**second, "agent": "Watcher", "compact": True})["next_step"] == "closed"


def check_mcp_audit(call, tools, database):
    assert tools["list_mcp_audit"]["_meta"]["ui"]["visibility"] == ["model", "app"]
    task = call("ui_create_task", {"title": "Audit", "description": "", "criteria": ["Check"],
                                    "placement": {"status": "ready", "priority": "normal"}})
    key = {"task_id": task["id"]}
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("list_mcp_audit", {"task_id": 0}, error=True)
    call("list_mcp_audit", {"task": task["id"]}, error=True)
    call("list_mcp_audit", {**key, "before_id": -1}, error=True)
    assert not call("list_mcp_audit", key)["items"]
    call("claim_task", {**claim, "agent": "Audit agent"})
    first, = call("list_mcp_audit", key)["items"]
    assert first["client"] == "signoff-smoke" and first["agent"] == "Audit agent"
    assert first["tool"] == "claim_task" and "status" in first["fields"]
    update = {**claim, "request_id": str(uuid.uuid4()), "note": "Private progress"}
    call("update_progress", {**update, "since": {**call("get_resume_context", claim)["change_cursor"],
                                               "event_id": -1}}, error=True)
    failed, old = call("list_mcp_audit", key)["items"]
    assert old == first and failed["outcome"] == "failed"
    call("update_progress", update)
    call("update_progress", update)
    assert len(call("list_mcp_audit", key)["items"]) == 3
    for i in range(18):
        call("add_task_comment", {**key, "agent": "Reviewer" if i else claim["claim_id"],
                                  "body": "Private comment", "request_id": str(uuid.uuid4())})
    before = call("ui_board_revision", {})
    page = call("list_mcp_audit", key)
    assert len(page["items"]) == 20 and page["items"][-1] == failed
    assert page["next_before_id"] == failed["id"]
    assert call("list_mcp_audit", {**key, "before_id": page["next_before_id"]}) == {
        "items": [first], "next_before_id": None}
    assert all(row["task_id"] == task["id"] for row in page["items"])
    assert page["items"][0]["resource"] == "comment" and page["items"][0]["agent"] == "Reviewer"
    assert call("ui_board_revision", {}) == before
    with closing(sqlite3.connect(database)) as db:
        saved = json.dumps(db.execute("SELECT * FROM mcp_audit WHERE task_id=?", (task["id"],)).fetchall())
    for sensitive in [claim["claim_id"], update["request_id"], "Private progress", "Private comment"]:
        assert sensitive not in saved


def check_handoff_summary(call):
    draft = {"title": "Handoff", "description": "Snapshot", "criteria": ["Check"]}
    task = call("ui_create_task", draft)
    key = {"task_id": task["id"]}
    claim = {**key, "claim_id": str(uuid.uuid4())}
    claimed = call("claim_task", {**claim, "agent": "Writer"})
    before = call("get_resume_context", claim)
    stamp = {"claim_id": claim["claim_id"], "expected_revision": claimed["edit_revision"]}
    comment = {**key, "agent": "Writer", "request_id": str(uuid.uuid4()),
               "body": "**Checked** the receipt in run 2. Restart pending.", "handoff": stamp}
    for invalid in ({"agent": "Other"}, {"handoff": {**stamp, "claim_id": str(uuid.uuid4())}},
                    {"body": "Secret " + claim["claim_id"].upper().replace("-", "")},
                    {"handoff": {**stamp, "expected_revision": stamp["expected_revision"] + 1}}):
        call("add_task_comment", {**comment, **invalid}, error=True)
    saved = call("add_task_comment", comment)
    assert saved == call("add_task_comment", comment)
    call("add_task_comment", {**comment, "body": "Overwritten"}, error=True)
    call("add_task_comment", {k: v for k, v in comment.items() if k != "handoff"}, error=True)
    delta = call("get_resume_context", {**claim, "since": before["resume_cursor"]})
    summary = delta["changes"]["handoff_summary"]
    assert summary["body"] == comment["body"] and summary["agent"] == "Writer"
    assert summary["revision"] == stamp["expected_revision"] and not summary["needs_review"]
    assert summary["comment_id"] == saved["id"] and claim["claim_id"] not in json.dumps(delta)
    detail = call("ui_get_task", key)
    assert len(detail["comments"]["items"]) == 1 and detail["task"]["status"] == "in_progress"
    assert "<strong>Checked</strong>" in detail["handoff_summary"]["body"]
    assert detail["handoff_summary"]["body"] == detail["comments"]["items"][0]["body"]
    assert call("get_task", key)["handoff_summary"] == summary
    assert detail["comments"]["items"][0]["handoff_revision"] == stamp["expected_revision"]
    for _ in range(11):
        call("ui_add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": "Other"})
    raw = call("get_task", key)
    assert raw["handoff_summary"] == summary and saved["id"] not in [c["id"] for c in raw["comments"]["items"]]
    assert call("ui_get_task", key)["handoff_summary"] == detail["handoff_summary"]
    call("ui_edit_task", {**key, "expected_revision": stamp["expected_revision"],
                         "draft": {**draft, "description": "New scope"}, "context": raw["task"]["context"]})
    call("add_task_comment", {**comment, "request_id": str(uuid.uuid4())}, error=True)
    assert call("get_resume_context", claim)["handoff_summary"] == {**summary, "needs_review": True}
