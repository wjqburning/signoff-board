import base64
from contextlib import closing
import sqlite3
import uuid
from smoke_evidence import check_preparation, check_requirement_changes


def check_task_batches(call, show, tools):
    assert tools["ui_get_task_batch"]["_meta"]["ui"]["visibility"] == ["app"]
    assert tools["propose_task_batch"].get("_meta", {}).get("ui") is None
    project = call("ui_create_project", {"name": "Batch smoke", "notes": ""})
    def step(title, *deps):
        return {"draft": {"title": title, "description": "**Details**", "criteria": ["Verify **result**"]},
                "depends_on": list(deps)}
    tasks = [step("Integration", 3, 2), step("API"), step("Client")]
    request = {"agent": "Smoke", "request_id": str(uuid.uuid4()), "tasks": tasks, "project_id": project["id"]}
    for invalid in [[], [step("A")] * 31, [step("A"), step(" a ")], [step("A", 0)], [step("A", 2)],
                    [step("A", 1)], [step("A", 2, 2), step("B")], [step("A", 2), step("B", 3), step("C", 1)],
                    [{"draft": {"title": "No check", "description": "", "criteria": []}}]]:
        call("propose_task_batch", {**request, "tasks": invalid}, error=True)
    call("propose_task_batch", {**request, "accept": True}, error=True)
    for accept in [False, True]:
        request["request_id"] = str(uuid.uuid4())
        ref = call("propose_task_batch", request)
        assert call("propose_task_batch", request) == ref
        call("propose_task_batch", {**request, "agent": "Other"}, error=True)
        call("propose_task_batch", {**request, "request_id": str(uuid.uuid4())}, error=True)
        proposal = call("ui_get_task_batch", ref)
        assert "<strong>Details</strong>" in proposal["proposal_html"][0]["description"]
        assert proposal["proposal_html"][0]["criteria"] == ["Verify <strong>result</strong>"]
        assert proposal["task_ids"] is None and proposal["project_name"] == "Batch smoke"
        preview = show("task_batch", id=ref["proposal_id"])
        assert preview["stages"] == [[2, 3], [1]] and preview["tasks"][0]["depends_on"] == [2, 3]
        assert any(item["decision_key"] == preview["decision_key"] for item in show("queue")["items"])
        assert call("get_project", {"project_id": project["id"]})["project"]["task_count"] == 0
        choice = {"kind": "decide_batch", **ref, "request_id": request["request_id"], "accept": accept}
        call("ui_plan", {"action": {**choice, "request_id": str(uuid.uuid4())}}, error=True)
        call("ui_plan", {"action": choice})
        call("ui_plan", {"action": choice}, error=True)
        assert call("propose_task_batch", request) == ref
        result = show("task_batch", id=ref["proposal_id"])
        assert "decision_key" not in result and result["decision"] == ("accepted" if accept else "rejected")
        assert not any(item["decision_key"] == preview["decision_key"] for item in show("queue")["items"])
        if not accept:
            assert result["task_ids"] is None
    first, second, third = result["task_ids"]
    created = call("get_task", {"task_id": first})
    assert created["task"]["project"]["id"] == project["id"] and created["task"]["status"] == "ready"
    assert not created["relations"].get("parent")
    assert {p["id"] for p in created["relations"]["prerequisites"]} == {second, third}
    assert any(r["resource"] == "task_batch" and r["resource_id"] == ref["proposal_id"]
               for r in call("list_mcp_audit", {})["items"])


    # Deleting a project must not silently turn its plan into unassigned tasks.
    project = call("ui_create_project", {"name": "Temporary batch project"})
    scope = {"project_id": project["id"]}
    proposal = {**request, **scope, "request_id": str(uuid.uuid4())}
    ref = call("propose_task_batch", proposal)
    call("ui_plan", {"action": {"kind": "archive_project", **scope, "value": True}})
    call("ui_plan", {"action": {"kind": "decide_batch", **ref, "request_id": proposal["request_id"],
                                "accept": True}}, error=True)
    assert show("task_batch", id=ref["proposal_id"])["decision"] is None
    call("ui_delete_project", {**scope, "expected_updated_at": call("get_project", scope)["project"]["updated_at"]})
    assert show("task_batch", id=ref["proposal_id"])["decision"] == "rejected"
    assert call("propose_task_batch", proposal) == ref



def check_planning(call, tools):
    for name in ("ui_plan", "ui_task_templates"):
        assert tools[name]["_meta"]["ui"]["visibility"] == ["app"]
    for name in ("report_defects", "propose_subtasks"):
        assert tools[name].get("_meta", {}).get("ui") is None

    def templates(kind, **fields):
        return call("ui_task_templates", {"action": {"kind": kind, **fields}})["items"]

    draft = {"title": "Plan smoke", "description": "**Plan**", "criteria": ["Start"]}
    (saved,) = templates("save", draft=draft)
    assert saved["draft"] == draft and templates("list") == [saved]
    call("ui_task_templates", {"action": {"kind": "save", "draft": draft}}, error=True)
    assert templates("delete", id=saved["id"]) == []

    project = call("ui_create_project", {"name": "Planning smoke", "notes": ""})
    scope = {"project_id": project["id"]}
    for kind, key in (("favorite", "favorite"), ("archive_project", "archived")):
        for value in (True, False):
            call("ui_plan", {"action": {"kind": kind, **scope, "value": value}})
            projects = call("ui_board_snapshot", {})["projects"]
            assert next(p for p in projects if p["id"] == project["id"])[key] is value

    reports = [{"agent": "Smoke", "request_id": str(uuid.uuid4()),
                "draft": {**scope, "title": title, "description": "On save"}}
               for title in ("App crash", "APP crash on save", " ")]
    first, second, invalid = call("report_defects", {"reports": reports})["reports"]
    assert first["status"] == second["status"] == "needs_review"
    assert second["possible_duplicates"][0]["id"] == first["id"] and "error" in invalid
    rows = call("list_mcp_audit", {})["items"][:3]
    assert {row["tool"] for row in rows} == {"report_defects"}
    assert len({row["operation"] for row in rows}) == 1
    assert rows[0]["outcome"] == "failed"
    assert {r["resource_id"] for r in rows[1:]} == {first["id"], second["id"]}
    assert all(row["agent"] == "Smoke" and row["resource"] == "defect" for row in rows[1:])
    retry = call("report_defects", {"reports": reports})["reports"]
    assert [r["id"] for r in retry[:2]] == [first["id"], second["id"]]

    assert second["possible_duplicates"][0]["match_reasons"] == ["title"]
    original = call("ui_get_defect", {"defect_id": first["id"]})
    source = call("ui_get_defect", {"defect_id": second["id"]})
    merged = call("ui_defect_action", {
        "defect_id": source["id"], "expected_revision": source["edit_revision"],
        "action": {"kind": "duplicate", "original_id": original["id"], "original_revision": original["edit_revision"]},
    })
    assert merged["duplicate_of"] == original["id"]
    assert call("ui_get_defect", {"defect_id": first["id"]})["merged_count"] == 1
    for tool in ("list_defects", "ui_list_defects"):
        linked, = call(tool, {"duplicate_of": original["id"]})["items"]
        assert linked["id"] == source["id"]
    undone = call("ui_defect_action", {"defect_id": source["id"], "expected_revision": merged["edit_revision"],
                                      "action": {"kind": "restore"}})
    assert undone["status"] == "needs_review" and undone["duplicate_of"] is None

    parent = call("ui_create_task", {**draft, **scope})
    task = {"task_id": parent["id"]}

    def detail():
        return call("ui_get_task", task)

    def plan(kind, **fields):
        revision = detail()["task"]["edit_revision"]
        return call("ui_plan", {"action": {"kind": kind, **task, "expected_revision": revision, **fields}})

    for accept in (False, True):
        request = {**task, "agent": "Smoke", "request_id": str(uuid.uuid4()),
                   "children": [{"draft": {**draft, "title": "First", "description": "**Prepare**", "criteria": ["Check **logs**"]}},
                                {"draft": {**draft, "title": "Second"}, "depends_on": [1]}]}
        proposal = call("propose_subtasks", request)
        assert call("propose_subtasks", request) == proposal
        assert call("propose_subtasks", {**request, "agent": " Smoke "}) == proposal
        call("propose_subtasks", {**request, "agent": "Other"}, error=True)
        call("propose_subtasks", {**request, "request_id": str(uuid.uuid4())}, error=True)
        proposed = detail()
        assert proposed["proposal"]["id"] == proposal["proposal_id"]
        assert "<strong>Prepare</strong>" in proposed["proposal_html"][0]["description"]
        assert proposed["proposal_html"][0]["criteria"] == ["Check <strong>logs</strong>"]
        assert call("get_task", task)["proposal"]["children"][0]["draft"]["description"] == "**Prepare**"
        assert not detail()["relations"]["children"]
        plan("decide", **proposal, accept=accept)
        assert call("propose_subtasks", request) == proposal
        assert not detail().get("proposal")
    children = {c["title"]: c["id"] for c in detail()["relations"]["children"]}
    blocked = {"task_id": children["Second"]}
    assert call("ui_get_task", blocked)["relations"]["prerequisites"][0]["id"] == children["First"]
    call("ui_plan", {"action": {"kind": "move", **blocked, "target": "in_progress",
                                "expected_revision": 0}}, error=True)
    plan("move", target="ready")
    rule = {"cadence": "monthly", "next_on": "2096-01-31"}
    plan("repeat", rule=rule)
    assert detail()["recurrence"] == rule
    plan("repeat", rule=None)
    assert not detail().get("recurrence")



def check_management(call, tools, png, database):
    names = """global_search get_project read_project_document create_project update_project delete_project
               create_task edit_task batch_tasks list_inbox list_archived_tasks unarchive_task delete_archived_task
               list_due_tasks get_week list_defects get_defect edit_defect add_attachments read_evidence task_git
               add_task_comment list_task_comments list_task_edits get_resume_context check_task_changes
               prepare_task convert_defect close_defect"""
    for name in names.split():
        assert tools[name].get("_meta", {}).get("ui") is None, name
    for name, tool in tools.items():
        if name.startswith("ui_"):
            assert tool["_meta"]["ui"]["visibility"] == ["app"], name

    yes = {"action": "accept", "content": {"confirm": True}}
    no = {"action": "accept", "content": {"confirm": False}}
    project = call("create_project", {"name": "Orchid", "notes": "Keep", "default_branch": "main"}, answer=yes)
    scope = {"project_id": project["id"]}
    version = {**scope, "expected_updated_at": project["updated_at"]}
    rename = {**version, "changes": {"name": "Orchid team", "default_branch": None}}
    updated = call("update_project", rename)
    assert updated["notes"] == "Keep" and not updated.get("default_branch")
    call("ui_update_project", {**version, "name": "Stale editor", "notes": "Old"}, error=True)
    call("ui_delete_project", version, error=True)
    assert call("get_project", scope)["project"] == updated
    call("update_project", rename, error=True)
    call("delete_project", version, error=True)
    version["expected_updated_at"] = updated["updated_at"]

    new = {**scope, "title": "Orchid task", "request_id": str(uuid.uuid4()), "context": {"branch": "feature"}}
    task = call("create_task", new)
    assert task["status"] == "planned" and task["priority"] == "normal"
    assert call("create_task", new) == task
    call("create_task", {**new, "placement": {"status": "planned", "priority": "high"}}, error=True)
    key = {"task_id": task["id"]}

    def task_version(t):
        return {"task_id": t["id"], "expected_revision": t["edit_revision"]}

    schedule = {"planned_date": "2028-02-28", "due_date": "2028-02-29"}
    patch = {**task_version(task), "changes": {"schedule": schedule, "priority": "high", "tags": ["release"]}}
    task = call("edit_task", patch)
    assert task["project"]["id"] == project["id"] and task["context"]["branch"] == "feature"
    assert task["priority"] == "high" and task["tags"] == ["release"]
    call("edit_task", patch, error=True)
    assert call("create_task", new)["id"] == task["id"]
    for period, date in (("planned_today", "2028-02-28"), ("due_today", "2028-02-29"), ("overdue", "2028-03-01")):
        page = call("list_due_tasks", {"date": date, "period": period, "filters": scope})
        assert [t["id"] for t in page["items"]] == [task["id"]]
    (lane,) = call("get_week", {"date": "2028-03-01", "filters": scope})["lanes"]
    assert lane["date"] == "2028-02-29" and lane["page"]["items"][0]["id"] == task["id"]
    scheduled = call("get_resume_context", key)
    task = call("edit_task", {**task_version(task), "changes": {"schedule": {"due_date": None}}})
    delta = call("get_resume_context", {**key, "since": scheduled["resume_cursor"]})
    assert delta["changes"]["task"]["due_date"] is None
    assert "planned_date" not in delta["changes"]["task"] and "project" not in delta["changes"]["task"]
    edited = call("list_mcp_audit", key)["items"][0]
    assert edited["outcome"] == "updated" and edited["fields"] == ["due_date"]
    assert "due_date" not in task and task["planned_date"] == "2028-02-28"
    log = {"name": "example.log", "data": base64.b64encode(b"sample").decode()}
    files = {"target": {"task": task["id"]}, "expected_revision": task["edit_revision"]}
    call("add_attachments", {**files, "files": [log, {"name": "bad", "data": "!"}]}, error=True)
    assert not call("get_task", key)["attachments"]
    task = call("add_attachments", {**files, "files": [log]})
    call("add_attachments", {**files, "files": [log]}, error=True)
    assert [item["name"] for item in call("get_task", key)["attachments"]] == ["example.log"]
    assert call("ui_edit_history", {"target": files["target"]})["items"][0]["actor"] == "Agent"

    edit_id = call("list_task_edits", key)["items"][0]["id"]
    question = {**key, "request_id": str(uuid.uuid4()), "body": "**Why?** <script>alert(1)</script>",
                "reference": {"edit": edit_id}, "files": [log]}
    assert "agent" in tools["add_task_comment"]["inputSchema"]["required"]
    call("add_task_comment", {**question, "agent": " "}, error=True)
    posted = call("ui_add_task_comment", question)
    assert call("ui_add_task_comment", question) == posted
    reply = {**key, "request_id": str(uuid.uuid4()), "agent": "Smoke", "body": "See `log`",
             "reference": {"comment": posted["id"]}, "files": [log]}
    receipt = call("add_task_comment", reply)
    assert call("add_task_comment", reply) == receipt
    call("add_task_comment", {**reply, "body": "changed"}, error=True)
    answer, original = call("list_task_comments", key)["items"]
    assert answer["agent"] == "Smoke" and answer["body"] == reply["body"]
    assert original["agent"] is None and original["reference"]["target"] == question["reference"]
    assert answer["reference"]["target"] == reply["reference"]
    assert call("get_task", key)["comments"]["items"] == [answer, original]
    detail = call("ui_get_task", key)
    assert len(detail["attachments"]) == 1 and detail["task"]["edit_revision"] == task["edit_revision"]
    html = detail["comments"]["items"][1]["body"]
    assert "<strong>Why?</strong>" in html and "<script>" not in html
    assert "<code>log</code>" in call("ui_list_task_comments", key)["items"][0]["body"]
    assert call("ui_read_attachment", {"attachment_id": answer["attachments"][0]["id"], "limit": 6})["data"] == log["data"]

    defect = call("report_defect", {"request_id": str(uuid.uuid4()), "agent": "Smoke",
                                   "draft": {**scope, "title": "Orchid issue", "description": "Evidence"}})
    defect_key = {"defect_id": defect["id"]}

    def defect_version(d):
        return {**defect_key, "expected_revision": d["edit_revision"]}

    edit = {**defect_version(defect), "changes": {"severity": "major"}}
    defect = call("edit_defect", edit)
    assert defect["description"] == "Evidence" and defect["status"] == "needs_review"
    call("edit_defect", edit, error=True)
    assert call("list_defects", {"severity": "major"})["items"][0]["id"] == defect["id"]
    defect = call("add_attachments", {"target": {"defect": defect["id"]}, "expected_revision": defect["edit_revision"],
                                      "files": [{"name": "screen.png", "data": png}]})
    assert {hit["kind"] for hit in call("global_search", {"query": "Orchid"})["items"]} == {"task", "project", "defect"}
    snapshot = call("get_project", scope)
    assert snapshot["task_count"] == snapshot["defect_count"] == 1
    call("convert_defect", defect_version(defect), answer={"action": "decline"}, error=True)
    assert not call("get_defect", defect_key)["task_id"]
    linked = call("convert_defect", defect_version(defect), answer=yes)
    assert call("get_task", {"task_id": linked["id"]})["attachments"] == defect["attachments"]
    call("close_defect", defect_version(call("get_defect", defect_key)), error=True)
    for action in ("start", "complete"):
        linked = call("ui_advance_task", {**task_version(linked), "action": action})
    verify = defect_version(call("get_defect", defect_key))
    call("close_defect", verify, answer=no, error=True)
    assert call("close_defect", verify, answer=yes)["status"] == "closed"

    def archive(t):
        batch = {"tasks": [task_version(t)], "action": {"kind": "archive"}}
        assert call("batch_tasks", {"batch": batch}) == {"changed": 1}
        (entry,) = call("list_archived_tasks", {})["items"]
        return task_version(entry)

    restored = call("unarchive_task", archive(linked))
    archived = archive(restored)
    call("delete_archived_task", archived, answer={"action": "cancel"}, error=True)
    assert call("delete_archived_task", archived, answer=yes)["deleted"]
    audit = call("list_mcp_audit", {"task_id": linked["id"]})["items"]
    assert [row["outcome"] for row in audit[:2]] == ["deleted", "failed"]
    assert all(row["tool"] == "delete_archived_task" for row in audit[:2])
    assert any(row["tool"] == "batch_tasks" and "archived_at" in row["fields"] for row in audit)
    assert any(row["tool"] == "close_defect" and row["outcome"] == "failed" for row in audit)
    assert not call("list_archived_tasks", {})["items"]

    def concurrent_update(_message):
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("UPDATE projects SET updated_at = '2028-03-01T00:00:00.000Z' WHERE id = ?", (project["id"],))
        return yes

    call("delete_project", version, answer=concurrent_update, error=True)
    version["expected_updated_at"] = call("get_project", scope)["project"]["updated_at"]
    assert call("delete_project", version, answer=yes)["deleted"]
    assert not call("get_task", key)["task"].get("project")
    check_preparation(call, database, yes)
    check_requirement_changes(call, database, yes)
