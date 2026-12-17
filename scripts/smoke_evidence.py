import base64
from contextlib import closing
import sqlite3
import uuid


def check_defect_retest(call, show):
    defect = call("ui_create_defect", {"draft": {"title": "Export crash", "description": "Tap Export"}})
    defect_key = {"defect_id": defect["id"]}
    task = call("ui_convert_defect", {**defect_key, "expected_revision": defect["edit_revision"]})
    key = {"task_id": task["id"]}
    ready = call("ui_edit_task", {**key, "expected_revision": task["edit_revision"], "context": {},
                 "draft": {"title": "Fix export", "description": "", "criteria": ["Export finishes"]}})
    call("ui_advance_task", {**key, "expected_revision": ready["edit_revision"], "action": "mark_ready"})
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Smoke"})
    current = call("get_defect", defect_key)
    retest = {**defect_key, "expected_revision": current["edit_revision"], "criterion": 1}
    report = {"summary": "Export works", "defect_retest": retest,
              "checks": [{"criterion": 1, "passed": True, "evidence": "On staging, tapped Export. File saved."}]}
    pending = call("record_verification", {**claim, "request_id": str(uuid.uuid4()), "verification": report})
    card = show("review", id=task["id"])
    assert card["can_close_defect"] and card["defect_retest"] == retest
    assert call("ui_get_task", key)["can_close_defect"]
    assert call("get_defect", defect_key)["status"] == "converted"
    decision = {**key, "verification_id": pending["latest_verification_id"], "decision": "approve_and_close", "note": ""}
    assert call("ui_review_task", decision)["status"] == "done"
    assert call("get_defect", defect_key)["status"] == "closed"
    call("ui_review_task", decision, error=True)



def check_grouped_evidence(call, request):
    task = call("ui_create_task", {"title": "Grouped", "description": "", "criteria": ["one", "two", "three"]})
    key = {"task_id": task["id"]}
    claim = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**claim, "agent": "Smoke"})
    group = {"criteria": [1, 2], "outcome": "passed", "evidence": "**Shared evidence**"}
    remaining = {"criteria": [3], "outcome": "not_run", "evidence": "No test fixture"}
    report = {"summary": "## Verification", "checks": [group, remaining], "references": ["https://example.test/7"]}

    def submission(checks):
        return {**claim, "request_id": str(uuid.uuid4()), "verification": {**report, "checks": checks}}

    for checks, reason in [
        ([group], "#3"), ([group, group], "#1"), ([{**group, "criteria": [1, 2, 4]}], "#4"),
        ([{**group, "criteria": []}], "at least one"), ([{**group, "evidence": " "}, remaining], "required"),
    ]:
        reply = request("tools/call", {"name": "record_verification", "arguments": submission(checks)})
        assert reply["isError"] and reason in reply["content"][0]["text"], reply
    for invalid in [{**group, "criteria": list(range(1, 22))}, {**group, "passed": True}]:
        call("record_verification", submission([invalid, remaining]), error=True)
    assert not call("get_task", key).get("latest_verification")
    first = submission(report["checks"])
    sent = call("record_verification", first)
    assert sent["status"] == "in_progress"
    assert call("record_verification", first) == sent
    call("record_verification", {**first, "verification": {**report, "summary": "Different"}}, error=True)
    raw = call("get_task", key)["latest_verification"]["verification"]
    for field in report:
        assert raw[field] == report[field]
    rendered = call("ui_get_task", key)["latest_verification"]
    assert rendered["verification_outcome"] == "not_run"
    assert "<strong>Shared evidence</strong>" in rendered["verification"]["checks"][0]["evidence"]
    blocked = submission([group, {**remaining, "outcome": "blocked"}])
    assert call("record_verification", blocked)["status"] == "in_progress"
    assert call("ui_get_task", key)["latest_verification"]["verification_outcome"] == "blocked"
    status = call("show_card", {"card": {"kind": "agent_status"}})["summary"]
    assert status["agent"]["items"][0]["id"] == task["id"]
    assert status["activity"][str(task["id"])]["verification_outcome"] == "blocked"
    assert status["activity"][str(task["id"])]["note"] == remaining["evidence"]

    def blockers():
        queue = call("ui_dashboard_snapshot", {"date": "2028-02-29", "pages": {"view": "queue", "queue": {"kind": "blocked"}}})["queue"]
        return [item for item in queue["items"] if item["id"] == task["id"]]

    (item,) = blockers()
    assert status["activity"][str(task["id"])]["decision_key"] == item["decision_key"]
    assert call("show_card", {"card": {"kind": "review", "id": task["id"]}})["summary"]["decision_key"] == item["decision_key"]
    assert item["attention"] and item["blocked"] and item["preview"] == remaining["evidence"]
    assert call("record_verification", blocked)["status"] == "in_progress"
    assert blockers() == [item]
    call("record_verification", submission([{**group, "outcome": "blocked"}, {**remaining, "outcome": "blocked"}]))
    (new_round,) = blockers()
    assert item["decision_key"] != new_round["decision_key"]
    call("update_progress", {**claim, "request_id": str(uuid.uuid4()), "note": "Fixture ready"})
    assert blockers() == []
    complete = [{**group, "criteria": [1, 2, 3]}]
    assert call("record_verification", submission(complete))["status"] == "in_review"
    call("record_verification", submission(complete), error=True)
    card = call("show_card", {"card": {"kind": "review", "id": task["id"]}})["summary"]
    assert card["checks"] == complete and card["outcome"] == "passed"
    assert card["references"] == report["references"] and card["summary"] == report["summary"]
    query = {**key, "verification_pages": 1}
    before = call("ui_get_task", query)
    assert [item["verification_outcome"] for item in before["earlier_verifications"]["items"]] == ["blocked", "blocked", "not_run"]
    backup = call("ui_backup", {"action": {"kind": "create"}})
    preview = call("ui_backup", {"action": {"kind": "preview", "id": backup["id"]}})
    call("ui_backup", {"action": {"kind": "restore", "token": preview["token"]}})
    after = call("ui_get_task", query)
    for field in ("latest_verification", "earlier_verifications"):
        assert after[field] == before[field]



def check_preparation(call, database, yes):
    def new_task(title, criteria):
        return call("create_task", {"title": title, "criteria": criteria, "request_id": str(uuid.uuid4())})

    def proposal(kind, item):
        return {"target": {kind: item["id"]}, "expected_revision": item["edit_revision"],
                "plan": "**Scope**\nCheck retries", "request_id": str(uuid.uuid4())}

    def detail(task):
        return call("get_task", {"task_id": task["id"]})

    parent = new_task("Preserve existing scope", ["Original check"])
    blocker = new_task("Wait for me", [])
    repair = call("report_defect", {"request_id": str(uuid.uuid4()), "agent": "Smoke",
                  "draft": {"title": "Duplicate request", "description": "Reproduce twice"}})
    request = proposal("defect", repair)
    call("prepare_task", request, error=True)
    request.update(add_criteria=["One record"], add_prerequisites=[blocker["id"]])
    call("prepare_task", {**request, "confirm": True}, error=True)
    for refusal in ({"action": "decline"}, {"action": "cancel"},
                    {"action": "accept", "content": {"confirm": False}}):
        call("prepare_task", request, answer=refusal, error=True)
    assert call("get_defect", {"defect_id": repair["id"]})["status"] == "needs_review"

    def approve_repair(message):
        assert request["plan"] in message and "One record" in message
        assert "Reproduce twice" in message and "Wait for me" in message
        return yes

    result = call("prepare_task", request, answer=approve_repair)
    assert result["status"] == "ready" and result["criteria"] == ["One record"]
    assert result["defect_id"] == repair["id"] and result["description"] == "Reproduce twice"
    assert call("get_defect", {"defect_id": repair["id"]})["task_id"] == result["id"]
    assert call("prepare_task", request) == result
    call("prepare_task", {**request, "plan": "Different"}, error=True)
    call("prepare_task", {**request, "request_id": str(uuid.uuid4())}, error=True)
    events = detail(result)["events"]["items"]
    assert [e["note"] for e in events if e["kind"] == "marked_ready"] == [request["plan"]]
    claim = {"task_id": result["id"], "agent": "Smoke", "claim_id": str(uuid.uuid4())}
    call("claim_task", claim, error=True)

    planned = proposal("task", parent)
    call("prepare_task", {**planned, "expected_revision": parent["edit_revision"] + 1}, error=True)
    call("prepare_task", {**planned, "add_prerequisites": [blocker["id"]] * 2}, error=True)
    call("prepare_task", {**planned, "add_prerequisites": [parent["id"]]}, error=True)
    call("prepare_task", {**planned, "add_criteria": parent["criteria"]}, error=True)

    def add_dependency(_message):
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("INSERT INTO task_dependencies(task_id, blocker_id) VALUES (?, ?)",
                       (parent["id"], result["id"]))
        return yes

    call("prepare_task", planned, answer=add_dependency, error=True)
    assert detail(parent)["task"] == parent
    call("prepare_task", {**planned, "add_prerequisites": [result["id"]]}, error=True)

    def approve_task(message):
        assert "Original check" in message and "Extra check" in message
        assert "Duplicate request" in message and planned["plan"] in message
        return yes

    prepared = call("prepare_task", {**planned, "add_criteria": ["Extra check"]}, answer=approve_task)
    assert prepared["id"] == parent["id"] and prepared["criteria"] == ["Original check", "Extra check"]
    assert [t["id"] for t in detail(parent)["relations"]["prerequisites"]] == [result["id"]]
    cycle = {**proposal("task", blocker), "add_criteria": ["Test"], "add_prerequisites": [parent["id"]]}
    call("prepare_task", cycle, error=True)
    assert detail(blocker)["task"] == blocker
    for action in ("start", "complete"):
        blocker = call("ui_advance_task", {"task_id": blocker["id"], "action": action,
                       "expected_revision": blocker["edit_revision"]})
    assert call("claim_task", claim)["status"] == "in_progress"
    assert call("claim_task", claim)["status"] == "in_progress"
    assert call("prepare_task", request)["status"] == "in_progress"
    assert sum(e["kind"] == "claimed" for e in detail(result)["events"]["items"]) == 1



def check_requirement_changes(call, database, yes):
    original = {"title": "Exports", "description": "**Both** formats", "criteria": ["CSV", "`JSON`"]}
    task = call("ui_create_task", original)
    key = {"task_id": task["id"]}
    claim = {**key, "claim_id": str(uuid.uuid4())}
    request = {**key, "expected_revision": task["edit_revision"],
               "changes": {"criteria": ["CSV"], "priority": "high"}}

    def read():
        return call("get_task", key)

    def accept_change(message):
        assert f'#{task["id"]}' in message and "Exports" in message
        assert "1. CSV" in message and "2. `JSON`" in message and "high" in message
        assert "Before" in message and "After" in message
        return yes

    call("edit_task", {**request, "confirm": True}, error=True)
    call("edit_task", request, answer={"action": "decline"}, error=True)
    assert read()["task"] == task
    call("claim_task", {**claim, "agent": "Agent A"})
    call("edit_task", request, error=True)
    call("edit_task", {**request, "claim_id": str(uuid.uuid4())}, error=True)
    owned = {**request, **claim}

    def change_revision(_message):
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("UPDATE tasks SET edit_revision=edit_revision+1 WHERE id=?", (task["id"],))
        return yes

    call("edit_task", owned, answer=change_revision, error=True)
    assert read()["task"]["criteria"] == original["criteria"]
    owned["expected_revision"] = read()["task"]["edit_revision"]
    original_context = call("get_resume_context", claim)
    cursor = original_context["change_cursor"]
    changed = call("edit_task", owned, answer=accept_change)
    assert changed["criteria"] == ["CSV"] and changed["priority"] == "high"
    call("edit_task", owned, error=True)
    assert call("claim_task", {**claim, "agent": "Agent A"}) == changed
    assert [e["execution_snapshot"] for e in read()["events"]["items"] if e["kind"] == "claimed"] == [original]
    start, = [e for e in call("ui_get_task", key)["events"]["items"] if e["kind"] == "claimed"]
    assert "<strong>Both</strong>" in start["execution_description_html"]
    assert "<code>JSON</code>" in start["execution_criteria_html"][1]
    change = read()["requirements_change"]
    assert change["fields"] == ["criteria"]
    resume = call("get_resume_context", claim)
    assert resume["requirements_change"] == change and resume["task"]["criteria"] == ["CSV"]
    delta = call("get_resume_context", {**claim, "since": original_context["resume_cursor"]})
    assert delta["changes"]["requirements_change"] == change
    assert delta["changes"]["task"]["criteria"] == ["CSV"] and "description" not in delta["changes"]["task"]
    assert delta["resume_cursor"] == resume["resume_cursor"]
    progress = {**claim, "request_id": str(uuid.uuid4()), "note": "Rechecking", "since": cursor}
    receipt = call("update_progress", progress)
    assert call("update_progress", progress) == receipt
    notice, = receipt["changes"]["notices"]
    assert notice["action"] == "recheck_requirements" and notice["fields"] == ["criteria"]
    assert notice["id"] == change["id"]
    cursor = receipt["changes"]["change_cursor"]
    meta = call("edit_task", {**key, "expected_revision": changed["edit_revision"],
                              "changes": {"title": " Exports ", "tags": ["urgent"]}})
    assert read()["requirements_change"] == change
    assert call("check_task_changes", {**key, "since": cursor})["notices"] == []
    check = {**claim, "request_id": str(uuid.uuid4()), "verification": {
        "summary": "Verified", "references": [],
        "checks": [{"criterion": 1, "passed": True, "evidence": "CSV exported"}]}}
    call("record_verification", check, error=True)
    review = call("record_verification", {**check, "requirements_change_id": change["id"]})
    assert review["status"] == "in_review"
    revise = {**claim, "expected_revision": meta["edit_revision"], "changes": {"description": "CSV only"}}
    call("edit_task", revise, answer={"action": "cancel"}, error=True)
    assert read()["task"] == review

    def accept_return(message):
        assert "Both" in message and "CSV only" in message and "Ready" in message
        return yes

    returned = call("edit_task", revise, answer=accept_return)
    assert returned["status"] == "ready"
    changes = call("check_task_changes", {**key, "since": cursor})
    assert changes["status"] == "ready"
    delta = call("get_resume_context", {**key, "since": resume["resume_cursor"]})
    assert delta["changes"]["latest_return"]["kind"] == "returned"
    assert delta["changes"]["active_claim_event_id"] is None and delta["changes"]["requirements_change"] is None
    assert delta["changes"]["latest_verification"]["summary"] == "Verified"
    assert delta["changes"]["task"]["description"] == "CSV only" and "criteria" not in delta["changes"]["task"]
    assert {n["action"] for n in changes["notices"]} == {"address_return", "recheck_requirements"}
    assert read()["latest_verification"]["verification_brief"]["description"] == original["description"]
    call("ui_review_task", {**key, "verification_id": review["latest_verification_id"],
                            "decision": "approve", "note": ""}, error=True)
    again = {**claim, "expected_revision": returned["edit_revision"], "changes": {"title": "Renamed"}}
    call("edit_task", again, error=True)
    fresh = {**key, "claim_id": str(uuid.uuid4())}
    call("claim_task", {**fresh, "agent": "Agent B"})
    call("edit_task", again, error=True)
    snapshots = [e["execution_snapshot"] for e in read()["events"]["items"] if e["kind"] == "claimed"]
    assert snapshots == [{**original, "description": "CSV only", "criteria": ["CSV"]}, original]

    call("ui_release_claim", {**key, "claim_event_id": read()["active_claim_event_id"], "reason": "Pause"})
    call("edit_task", {**again, **fresh}, error=True)
    assert read()["task"]["title"] == original["title"]
    manual = call("ui_create_task", original)
    action = {"task_id": manual["id"], "expected_revision": manual["edit_revision"], "action": "start"}
    call("ui_advance_task", action)
    assert call("get_task", {"task_id": manual["id"]})["events"]["items"][0]["execution_snapshot"] == original



def check_evidence(call, request, png, database):
    yes = {"action": "accept", "content": {"confirm": True}}

    def upload(name, data):
        return {"name": name, "data": base64.b64encode(data).decode()}

    report = call("report_defect", {"request_id": str(uuid.uuid4()), "agent": "Reporter",
                  "draft": {"title": "Evidence", "description": "Check screenshot"}})
    defect_id = report["id"]
    linked = call("add_attachments", {"target": {"defect": defect_id},
                  "expected_revision": report["edit_revision"], "files": [{"name": "screen.png", "data": png}]})
    repair = call("prepare_task", {"target": {"defect": defect_id}, "expected_revision": linked["edit_revision"],
                  "request_id": str(uuid.uuid4()), "plan": "Read evidence", "add_criteria": ["Validate"]}, answer=yes)
    key = {"task_id": repair["id"]}
    log = upload("build.log", "测验✓end".encode())
    files = [log, upload("secret.log", b"token=private-example\nok"),
             upload("payload.log", b"a\0b"), upload("wrong.png", b"not an image"),
             upload("private.key", b"private-example"), upload("empty.txt", b"")]
    task = call("add_attachments", {"target": {"task": repair["id"]},
                "expected_revision": repair["edit_revision"], "files": files})
    comment = call("ui_add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": "Evidence",
                   "files": [upload("quote.txt", b"comment-only")]})
    call("ui_add_task_comment", {**key, "request_id": str(uuid.uuid4()), "body": "See above",
         "reference": {"comment": comment["id"]}})
    detail = call("get_task", key)
    ids = {f["name"]: f["id"] for f in detail["attachments"]}
    reply, quoted = detail["comments"]["items"]
    comment_file = quoted["attachments"][0]["id"]
    claim = {**key, "claim_id": str(uuid.uuid4())}
    target = {**claim, "attachment_id": ids["build.log"]}

    def denied(args, reason, answer=None):
        response = request("tools/call", {"name": "read_evidence", "arguments": args}, answer=answer)
        assert response["isError"] and not response.get("structuredContent"), response
        assert reason in response["content"][0]["text"], response
        assert "private-example" not in str(response) and "comment-only" not in str(response)

    denied(target, "claim")
    call("claim_task", {**claim, "agent": "Reader"})
    denied({**target, "claim_id": str(uuid.uuid4())}, "claim")
    for extra in ({"path": "/tmp/build.log"}, {"confirm": True}):
        call("read_evidence", {**target, **extra}, error=True)
    for name in ("secret.log", "payload.log", "wrong.png", "private.key", "empty.txt"):
        call("read_evidence", {**target, "attachment_id": ids[name]}, error=True)
    denied({**target, "attachment_id": ids["secret.log"], "offset": 22}, "credentials")
    denied({**target, "offset": 1}, "UTF-8")
    denied({**target, "max_bytes": 65537}, "65536")
    denied({**target, "max_bytes": 1}, "UTF-8")
    denied(target, "declined", {"action": "decline"})
    denied(target, "cancel", {"action": "cancel"})

    def approve_range(message):
        assert "Reader" in message and "build.log" in message and "3 bytes" in message
        assert "测验" not in message and claim["claim_id"] not in message
        return yes

    first = call("read_evidence", {**target, "max_bytes": 5}, answer=approve_range)
    assert first["source"] == {"task": task["id"]} and first["text"] == "测" and first["next_offset"] == 3
    last = call("read_evidence", {**target, "offset": first["next_offset"]}, answer=yes)
    assert last["text"] == "验✓end" and last["next_offset"] is None

    quote = {**claim, "attachment_id": comment_file, "comment_id": comment["id"]}
    denied({**claim, "attachment_id": comment_file}, "comment_id")
    denied({**quote, "comment_id": reply["id"]}, "comment_id")
    denied({**target, "comment_id": comment["id"]}, "comment_id")
    excerpt = call("read_evidence", quote, answer=yes)
    assert excerpt["source"] == {"comment": comment["id"]} and excerpt["text"] == "comment-only"
    screenshot = {**claim, "attachment_id": ids["screen.png"]}
    denied({**screenshot, "offset": 0}, "range")
    response = request("tools/call", {"name": "read_evidence", "arguments": screenshot}, answer=yes)
    meta = response["structuredContent"]
    assert meta["source"] == {"defect": defect_id} and meta["width"] == meta["height"] == 64
    _, image = response["content"]
    assert image["type"] == "image" and image["mimeType"] == "image/png"
    assert base64.b64decode(image["data"]).startswith(b"\x89PNG") and "png" not in meta

    other = call("ui_create_task", {"title": "Unrelated", "description": "", "criteria": ["Check"]})
    unrelated = {"task_id": other["id"], "claim_id": str(uuid.uuid4())}
    call("claim_task", {**unrelated, "agent": "Reader"})
    for evidence in (target, quote, screenshot):
        denied({**evidence, **unrelated}, "unavailable")

    def replace_file(_message):
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("UPDATE attachments SET content=? WHERE id=?", (b"new contents", ids["build.log"]))
        return yes

    denied(target, "changed", replace_file)
    active = call("get_task", key)["active_claim_event_id"]
    call("ui_release_claim", {**key, "claim_event_id": active, "reason": "Pause"})
    denied(quote, "claim")
