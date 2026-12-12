#!/usr/bin/env python3
"""Exercise the installed stdio entrypoint with a scratch database."""
import base64
from contextlib import closing
import json
import os
import pathlib
import sqlite3
import subprocess
import sys
import tempfile
import uuid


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
    retry = call("report_defects", {"reports": reports})["reports"]
    assert [r["id"] for r in retry[:2]] == [first["id"], second["id"]]

    parent = call("ui_create_task", {**draft, **scope})
    task = {"task_id": parent["id"]}

    def detail():
        return call("ui_get_task", task)

    def plan(kind, **fields):
        revision = detail()["task"]["edit_revision"]
        return call("ui_plan", {"action": {"kind": kind, **task, "expected_revision": revision, **fields}})

    for accept in (False, True):
        request = {**task, "agent": "Smoke", "request_id": str(uuid.uuid4()),
                   "children": [{"draft": {**draft, "title": "First"}},
                                {"draft": {**draft, "title": "Second"}, "depends_on": [1]}]}
        proposal = call("propose_subtasks", request)
        assert call("propose_subtasks", request) == proposal
        assert detail()["proposal"]["id"] == proposal["proposal_id"]
        assert not detail()["relations"]["children"]
        plan("decide", **proposal, accept=accept)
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
    names = """global_search get_project create_project update_project delete_project
               create_task edit_task batch_tasks list_archived_tasks unarchive_task delete_archived_task
               list_due_tasks get_week list_defects get_defect edit_defect add_attachments
               convert_defect close_defect"""
    for name in names.split():
        assert tools[name].get("_meta", {}).get("ui") is None, name
    for name, tool in tools.items():
        if name.startswith("ui_"):
            assert tool["_meta"]["ui"]["visibility"] == ["app"], name

    yes = {"action": "accept", "content": {"confirm": True}}
    no = {"action": "accept", "content": {"confirm": False}}
    project = call("create_project", {"name": "Orchid", "notes": "Keep", "default_branch": "main"})
    scope = {"project_id": project["id"]}
    version = {**scope, "expected_updated_at": project["updated_at"]}
    rename = {**version, "changes": {"name": "Orchid team", "default_branch": None}}
    updated = call("update_project", rename)
    assert updated["notes"] == "Keep" and not updated.get("default_branch")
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
    task = call("edit_task", {**task_version(task), "changes": {"schedule": {"due_date": None}}})
    assert "due_date" not in task and task["planned_date"] == "2028-02-28"
    log = {"name": "example.log", "data": base64.b64encode(b"sample").decode()}
    files = {"target": {"task": task["id"]}, "expected_revision": task["edit_revision"]}
    call("add_attachments", {**files, "files": [log, {"name": "bad", "data": "!"}]}, error=True)
    assert not call("get_task", key)["attachments"]
    task = call("add_attachments", {**files, "files": [log]})
    call("add_attachments", {**files, "files": [log]}, error=True)
    assert [item["name"] for item in call("get_task", key)["attachments"]] == ["example.log"]
    assert call("ui_edit_history", {"target": files["target"]})["items"][0]["actor"] == "Agent"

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
    assert not call("list_archived_tasks", {})["items"]

    def concurrent_update():
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("UPDATE projects SET updated_at = '2028-03-01T00:00:00.000Z' WHERE id = ?", (project["id"],))
        return yes

    call("delete_project", version, answer=concurrent_update, error=True)
    version["expected_updated_at"] = call("get_project", scope)["project"]["updated_at"]
    assert call("delete_project", version, answer=yes)["deleted"]
    assert not call("get_task", key)["task"].get("project")


def smoke(binary, directory, *, live_ui=False, management=False):
    database = pathlib.Path(directory) / "board.sqlite3"
    environment = {**os.environ, "SIGNOFF_BOARD_DB": str(database)}
    environment.pop("SIGNOFF_BOARD_UI_SOURCE", None)
    if live_ui:
        source = pathlib.Path(directory) / "board.html"
        first = '<h1>First edit</h1>'
        second = '<h1>Second edit</h1>'
        source.write_text(first, encoding="utf-8")
        environment["SIGNOFF_BOARD_UI_SOURCE"] = str(source)
    with subprocess.Popen(
        [binary],
        env=environment,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    ) as server:
        next_id = 0

        def request(method, params=None, *, notification=False, answer=None):
            nonlocal next_id
            message = {"jsonrpc": "2.0", "method": method}
            if params is not None:
                message["params"] = params
            if not notification:
                next_id += 1
                message["id"] = next_id
            print(json.dumps(message), file=server.stdin, flush=True)
            if notification:
                return None
            response = json.loads(server.stdout.readline())
            if answer is not None:
                assert response.get("method") == "elicitation/create", response
                form = response["params"]
                assert "#" in form["message"]
                assert form["requestedSchema"]["properties"]["confirm"]["type"] == "boolean"
                if callable(answer):
                    answer = answer()
                reply = {"jsonrpc": "2.0", "id": response["id"], "result": answer}
                print(json.dumps(reply), file=server.stdin, flush=True)
                response = json.loads(server.stdout.readline())
            assert response["id"] == next_id and "error" not in response, response
            return response["result"]

        def call(name, arguments, *, error=False, answer=None):
            result = request("tools/call", {"name": name, "arguments": arguments}, answer=answer)
            assert bool(result.get("isError")) == error, result
            return result.get("structuredContent")

        try:
            request("initialize", {
                "protocolVersion": "2025-11-25",
                "capabilities": {"elicitation": {"form": {}}} if management else {},
                "clientInfo": {"name": "signoff-smoke", "version": "0.1.0"},
            })
            request("notifications/initialized", {}, notification=True)
            tools = {tool["name"]: tool for tool in request("tools/list")["tools"]}
            assert tools["open_board"]["title"] == "验收看板"
            board = tools["open_board"]["_meta"]
            assert board["ui"]["resourceUri"] == "ui://signoff-board/board.html"
            assert {"type": "global"} in board["openai/ui"]["entrypoints"]
            ag_entrypoints = board["com.google.antigravity/ui"]["entrypoints"]
            assert {"type": "aux_pane", "title": "验收看板"} in ag_entrypoints
            assert {"type": "global", "title": "验收看板"} in ag_entrypoints
            (icon,) = tools["open_board"]["icons"]
            assert icon["mimeType"] == "image/png" and icon["sizes"] == ["64x64"]
            header, encoded = icon["src"].split(",", 1)
            assert header == "data:image/png;base64"
            png = base64.b64decode(encoded, validate=True)
            assert png.startswith(b"\x89PNG\r\n\x1a\n")
            assert png[16:24] == b"\x00\x00\x00\x40" * 2
            for tool in ("ui_read_attachment", "ui_export_attachment"):
                assert tools[tool]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_review_task"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_release_claim"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_archive_task"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_unarchive_task"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_delete_archived_task"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_advance_task"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_list_archived"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_edit_history"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_verification_history"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_global_search"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_batch_tasks"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_edit_task_card"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_dashboard_snapshot"]["_meta"]["ui"]["visibility"] == ["app"]
            dashboard_date = {"date": "2028-02-29"}
            call("ui_dashboard_snapshot", {"date": "2028-02-30"}, error=True)
            assert tools["ui_backup"]["_meta"]["ui"]["visibility"] == ["app"]
            assert call("ui_backup", {"action": {"kind": "list"}})["automatic"]
            saved = call("ui_backup", {"action": {"kind": "create"}})
            preview = call("ui_backup", {"action": {"kind": "preview", "id": saved["id"]}})
            with closing(sqlite3.connect(database)) as db:
                task_count = db.execute("SELECT count(*) FROM tasks").fetchone()[0]
            assert preview["token"] and preview["counts"]["tasks"] == task_count
            call("ui_backup", {"action": {"kind": "restore", "token": "invalid"}}, error=True)
            assert tools["ui_board_source"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_board_revision"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_preview_task_source"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_preview_markdown"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_open_codex_chat"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_open_codex_draft"]["_meta"]["ui"]["visibility"] == ["app"]
            call("ui_open_codex_draft", {"url": "codex://new", "prompt": "Retry"}, error=True)
            call("ui_open_codex_draft", {"url": f"codex://threads/{uuid.uuid4()}", "prompt": " "}, error=True)
            assert tools["ui_start_agent_task"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_create_project"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_project_snapshot"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_update_project"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["ui_delete_project"]["_meta"]["ui"]["visibility"] == ["app"]
            assert "list_projects" in tools
            assert "link_codex_session" in tools and "link_agent_session" in tools
            assert "ui_agent_setup" not in tools
            assert "create_task_from_source" in tools
            resources = {r["uri"] for r in request("resources/list")["resources"]}
            uri = board["ui"]["resourceUri"]
            card_uri = "ui://signoff-board/card.html"
            assert uri in resources and card_uri in resources
            assert tools["show_card"]["_meta"] == {"ui": {"resourceUri": card_uri}}
            inline = request("resources/read", {"uri": card_uri})["contents"][0]
            assert inline["mimeType"] == "text/html;profile=mcp-app"
            assert inline["uri"] == card_uri and "<html data-inline" in inline["text"]
            assert "ui/notifications/tool-result" in inline["text"]
            assert "__TAURI_SCRIPT_NONCE__" not in inline["text"]
            for name in ("ui_editor_options", "ui_project_overview"):
                assert tools[name]["_meta"]["ui"]["visibility"] == ["app"]
            resource = request("resources/read", {"uri": uri})["contents"][0]
            assert "<html data-inline" not in resource["text"]
            assert resource["mimeType"] == "text/html;profile=mcp-app"
            assert "ui_board_source" in resource["text"] and "tools/call" in resource["text"]

            if management:
                check_management(call, tools, encoded, database)
                return
            if live_ui:
                assert call("ui_board_source", {})["html"] == first
                source.write_text(second, encoding="utf-8")
                assert call("ui_board_source", {})["html"] == second
                source.unlink()
                call("ui_board_source", {}, error=True)
                source.write_text(first, encoding="utf-8")
                assert call("ui_board_source", {})["html"] == first
                return

            def show(kind, **fields):
                target = {"kind": kind, **fields}
                reply = request("tools/call", {"name": "show_card", "arguments": {"card": target}})
                output = reply["structuredContent"]
                assert not reply.get("isError") and output["card"] == target
                assert json.loads(reply["content"][0]["text"]) == output
                return output["summary"]

            assert "registerSignoffBoard" in call("ui_board_source", {})["html"]
            initial_revision = call("ui_board_revision", {})
            assert call("ui_board_revision", {}) == initial_revision

            personal = call("ui_create_task", {
                "title": "MCP personal", "description": "", "criteria": [],
                "placement": {"status": "planned", "priority": "high"},
            })
            call("show_card", {"card": {"kind": "task", "id": 999999}}, error=True)
            call("show_card", {"card": {"kind": "review", "id": personal["id"]}}, error=True)
            call("show_card", {"card": {"kind": "plan", "date": "2027-02-29"}}, error=True)
            assert show("task", id=personal["id"])["title"] == personal["title"]
            assert show("ready")["items"] == []
            assert personal["status"] == "planned" and personal["priority"] == "high"
            assert call("list_tasks", {"status": "planned"})["items"][0]["id"] == personal["id"]
            assert call("list_tasks", {"status": "ready"})["items"] == []
            advance = {"task_id": personal["id"], "expected_revision": personal["edit_revision"]}
            call("ui_advance_task", {**advance, "action": "mark_ready"}, error=True)
            started = call("ui_advance_task", {**advance, "action": "start"})
            assert started["status"] == "in_progress" and started["agent"] is None
            completed = call("ui_advance_task", {**advance, "expected_revision": started["edit_revision"], "action": "complete"})
            assert completed["status"] == "done" and completed["latest_verification_id"] is None
            call("ui_archive_task", {"task_id": personal["id"]})
            initial_revision = call("ui_board_revision", {})

            description = "- Check transport.\n- Read [the report](https://example.com/report)."
            original_criteria = ["Check **transport** with `curl`."]
            original_criteria_html = ["Check <strong>transport</strong> with <code>curl</code>."]
            preview = call("ui_preview_markdown", {"source": description})
            call("ui_preview_markdown", {"source": "x" * 16_001}, error=True)
            assert call("ui_board_revision", {}) == initial_revision
            working_chat = f"codex://threads/{uuid.uuid4()}"
            project = call("ui_create_project", {
                "name": "Smoke Repo",
                "repository": "https://github.com/example/smoke",
                "default_branch": "main",
                "notes": "Run smoke checks.",
            })
            assert call("list_projects", {})["items"][0]["id"] == project["id"]
            updated_project = call("ui_update_project", {
                "project_id": project["id"],
                "name": "Smoke Board",
                "repository": "https://github.com/example/smoke",
                "default_branch": "main",
                "notes": "Updated notes.",
            })
            assert updated_project["name"] == "Smoke Board"
            task = call("ui_create_task", {
                "title": "MCP smoke", "description": description, "criteria": original_criteria,
                "project_id": project["id"],
                "context": {"session_url": working_chat},
            })
            assert task["project"]["name"] == "Smoke Board"
            task_id = task["id"]
            assert call("ui_board_revision", {}) != initial_revision
            assert call("list_tasks", {"status": "ready", "filters": {"project_id": project["id"]}})["items"][0]["id"] == task_id
            ready = call("ui_board_snapshot", {"status": "ready"})["lanes"][0]
            assert ready["page"]["items"][0]["id"] == task_id
            assert show("ready")["items"][0]["id"] == task_id
            assert show("project", id=project["id"])["task_count"] == 1
            assert call("ui_project_overview", {"project_id": project["id"]})["unfinished_count"] == 1
            assert call("ui_editor_options", {})["projects"][0]["id"] == project["id"]
            assert call("ui_board_snapshot", {})["projects"][0]["task_count"] == 1
            claim_id = str(uuid.uuid4())
            claim = {"task_id": task_id, "claim_id": claim_id}
            call("claim_task", {**claim, "agent": "Codex"})
            call("claim_task", {**claim, "claim_id": str(uuid.uuid4()), "agent": "Other"}, error=True)
            running = call("ui_dashboard_snapshot", dashboard_date)
            assert running["agent"]["items"][0]["id"] == task_id
            assert running["activity"][str(task_id)]["kind"] == "claimed"
            assert running["projects"][0]["id"] == project["id"]
            before_progress = call("ui_board_revision", {})
            call("update_progress", {
                **claim,
                "request_id": str(uuid.uuid4()),
                "note": "Ran acceptance checks.\n\n```sh\ncargo test\n```",
            })
            assert call("ui_board_revision", {}) != before_progress
            verification = {
                "summary": "**Acceptance check passed.**",
                "files": ["src/lib.rs"], "commits": ["abc1234"], "tests": ["cargo test passed"],
                "checks": [{"criterion": 1, "passed": True, "evidence": "1. Observed the expected output."}],
                "references": ["https://example.com/artifact"],
            }
            passed = call("record_verification", {
                **claim, "request_id": str(uuid.uuid4()), "verification": verification,
            })
            assert passed["status"] == "in_review"
            raw = call("get_task", {"task_id": task_id})
            card_review = show("review", id=task_id)
            assert card_review["verification_id"] == raw["latest_verification"]["id"]
            assert card_review["checks"] == verification["checks"]
            assert raw["task"]["description"] == description
            assert raw["task"]["criteria"] == original_criteria
            assert raw["latest_verification"]["verification_criteria"] == original_criteria
            rendered = call("ui_get_task", {"task_id": task_id})
            assert rendered["task"]["description"] == preview["html"]
            assert rendered["criteria_html"] == original_criteria_html
            assert "<ul>" in rendered["task"]["description"]
            assert 'href="https://example.com/report"' in rendered["task"]["description"]
            assert "<pre><code" in next(event for event in rendered["events"]["items"] if event["kind"] == "progress")["note"]
            latest = rendered["latest_verification"]
            for field in ("files", "commits", "tests"):
                assert latest["verification"][field] == verification[field]
            assert latest["verification_criteria"] == original_criteria
            assert latest["verification_criteria_html"] == original_criteria_html
            assert "<strong>Acceptance check passed.</strong>" in latest["note"]
            assert "<ol>" in latest["verification"]["checks"][0]["evidence"]
            assert 'href="https://example.com/artifact"' in latest["verification"]["references"][0]
            pending = call("list_tasks", {"status": "in_review"})["items"][0]
            assert pending["submitted_for_review_at"] == latest["created_at"]
            review_lane = next(lane for lane in call("ui_board_snapshot", {})["lanes"] if lane["status"] == "in_review")
            assert review_lane["page"]["items"][0] == pending
            waiting = call("ui_dashboard_snapshot", dashboard_date)
            assert waiting["review"]["items"] == [pending] and waiting["agent"]["total"] == 0

            call("ui_review_task", {
                "task_id": task_id, "verification_id": latest["id"],
                "decision": "return", "note": "Please include **fresh evidence**.",
            })
            returned = call("get_task", {"task_id": task_id})
            assert returned["task"]["status"] == "ready"
            assert returned["task"]["context"]["session_url"] == working_chat
            assert returned["latest_return"]["note"] == "Please include **fresh evidence**."
            interrupted = call("ui_dashboard_snapshot", dashboard_date)
            assert interrupted["interrupted"]["items"][0]["id"] == task_id
            assert interrupted["activity"][str(task_id)]["kind"] == "returned"
            assert interrupted["activity"][str(task_id)]["agent"] == "Codex"
            call("ui_edit_task", {
                "task_id": task_id, "expected_revision": returned["task"]["edit_revision"],
                "draft": {"title": "MCP smoke", "description": description, "criteria": ["Check the **retry**."]},
                "project_id": project["id"],
                "context": returned["task"]["context"],
            })
            new_claim = {**claim, "claim_id": str(uuid.uuid4())}
            call("claim_task", {**new_claim, "agent": "Codex"})
            assert not call("ui_dashboard_snapshot", dashboard_date)["interrupted"]["items"]
            for _ in range(50):
                call("update_progress", {**new_claim, "request_id": str(uuid.uuid4()), "note": "Retesting."})
            current = call("ui_get_task", {"task_id": task_id})
            assert all(event["kind"] != "returned" for event in current["events"]["items"])
            assert "<strong>fresh evidence</strong>" in current["latest_return"]["note"]

            history_ids = [latest["id"]]
            for _ in range(10):
                failed = call("record_verification", {
                    **new_claim, "request_id": str(uuid.uuid4()), "verification": {
                        "summary": "Check failed.",
                        "checks": [{"criterion": 1, "passed": False, "evidence": "Observed a **failure**."}],
                        "references": [],
                    },
                })
                assert failed["status"] == "in_progress"
                history_ids.append(failed["latest_verification_id"])

            passed = call("record_verification", {
                **new_claim, "request_id": str(uuid.uuid4()), "verification": verification,
            })
            assert passed["context"]["session_url"] == working_chat
            history = call("ui_verification_history", {
                "task_id": task_id, "before_event_id": passed["latest_verification_id"],
            })
            assert [event["id"] for event in history["items"]] == history_ids[:0:-1]
            assert history["items"][0]["verification_criteria_html"] == ["Check the <strong>retry</strong>."]
            assert "<strong>failure</strong>" in history["items"][0]["verification"]["checks"][0]["evidence"]
            older = call("ui_verification_history", {"task_id": task_id, "before_event_id": history["next_before_id"]})
            assert [event["id"] for event in older["items"]] == history_ids[:1]
            assert older["items"][0]["verification_criteria_html"] == original_criteria_html
            assert older["next_before_id"] is None
            expanded = call("ui_get_task", {
                "task_id": task_id, "activity_pages": 2, "verification_pages": 2,
            })
            assert any(event["kind"] == "returned" for event in expanded["events"]["items"])
            assert [event["id"] for event in expanded["earlier_verifications"]["items"]] == list(reversed(history_ids))
            assert "<strong>failure</strong>" in expanded["earlier_verifications"]["items"][0]["verification"]["checks"][0]["evidence"]

            release_task = call("ui_create_task", {
                "title": "MCP release", "description": "", "criteria": ["The check passes."],
            })["id"]
            abandoned = {"task_id": release_task, "claim_id": str(uuid.uuid4())}
            call("claim_task", {**abandoned, "agent": "Codex"})
            active_claim = call("ui_get_task", {"task_id": release_task})["active_claim_event_id"]
            assert call("ui_release_claim", {
                "task_id": release_task, "claim_event_id": active_claim, "reason": "Agent paused. **Retry later.**",
            })["status"] == "ready"
            reopened = call("ui_get_task", {"task_id": release_task})
            assert "active_claim_event_id" not in reopened
            assert "<strong>Retry later.</strong>" in reopened["latest_release"]["note"]
            call("claim_task", {"task_id": release_task, "claim_id": str(uuid.uuid4()), "agent": "Codex"})
            call("ui_release_claim", {
                "task_id": release_task, "claim_event_id": active_claim, "reason": "Stale claim",
            }, error=True)
            call("update_progress", {**abandoned, "request_id": str(uuid.uuid4()), "note": "Stale update"}, error=True)

            call("ui_review_task", {
                "task_id": task_id, "verification_id": passed["latest_verification_id"],
                "decision": "approve", "note": "Reviewed.",
            })
            assert call("get_task", {"task_id": task_id})["task"]["status"] == "done"
            call("ui_archive_task", {"task_id": release_task}, error=True)
            revision_before_archive = call("ui_board_revision", {})
            archived = call("ui_archive_task", {"task_id": task_id})
            assert archived["status"] == "done" and archived["archived_at"]
            assert call("ui_board_revision", {}) != revision_before_archive
            assert call("list_tasks", {"status": "done"})["items"] == []
            archive = call("ui_board_snapshot", {"scope": "archive"})
            assert len(archive["lanes"]) == 1
            assert archive["lanes"][0]["page"]["items"] == call("ui_list_archived", {})["items"]
            assert archive["lanes"][0]["page"]["items"][0]["id"] == task_id
            project_page = call("ui_project_snapshot", {"project_id": project["id"]})
            assert project_page["tasks"]["items"] == [archive["lanes"][0]["page"]["items"][0]]
            assert project_page["defect_count"] == 0
            archived_detail = call("ui_get_task", {"task_id": task_id, "activity_pages": 2, "verification_pages": 2})
            assert archived_detail["task"]["archived_at"] == archived["archived_at"]
            assert archived_detail["latest_verification"]["id"] == passed["latest_verification_id"]
            assert archived_detail["events"]["items"][0]["kind"] == "approved"
            assert "Reviewed." in archived_detail["events"]["items"][0]["note"]
            assert len(archived_detail["earlier_verifications"]["items"]) == len(history_ids)
            assert archive["lanes"][0]["page"]["items"][0]["archived_revision"] == archived["edit_revision"]
            restore = {"task_id": task_id, "expected_revision": archived["edit_revision"]}
            restored = call("ui_unarchive_task", restore)
            assert restored["status"] == "done" and not restored.get("archived_at")
            assert call("ui_get_task", {"task_id": task_id})["latest_verification"]["id"] == passed["latest_verification_id"]
            call("ui_delete_archived_task", restore, error=True)
            archived = call("ui_archive_task", {"task_id": task_id})

            seeded = [call("ui_create_task", {
                "title": f"Page test {index}", "description": "", "criteria": ["Appears in board."],
            })["id"] for index in range(52)]
            deep = call("ui_board_snapshot", {
                "status": "ready", "filters": {"query": "Page test"}, "lane_pages": {"ready": 2},
            })["lanes"][0]["page"]
            assert [task["id"] for task in deep["items"]] == list(reversed(seeded))
            assert deep["next_before_id"] is None
            call("claim_task", {"task_id": seeded[0], "claim_id": str(uuid.uuid4()), "agent": "Codex"})
            moved = {lane["status"]: lane["page"]["items"] for lane in call("ui_board_snapshot", {"lane_pages": {"ready": 2}})["lanes"]}
            assert all(task["id"] != seeded[0] for task in moved["ready"])
            assert any(task["id"] == seeded[0] for task in moved["in_progress"])

            chat_url = f"codex://threads/{uuid.uuid4()}"
            preview = call("ui_preview_task_source", {"url": chat_url})
            assert preview["source"] == {"kind": "codex_chat", "url": chat_url}
            call("ui_open_codex_chat", {"url": "https://example.com/elsewhere"}, error=True)
            call("ui_preview_task_source", {"url": "https://github.com@example.com/repo/issues/12"}, error=True)
            input_data = {
                "source_url": chat_url, "request_id": str(uuid.uuid4()), "title": "Imported chat",
                "description": "Discussed the **checks**.", "criteria": ["Verify the imported draft."],
            }
            imported = call("create_task_from_source", input_data)
            assert imported["source"] == preview["source"] and imported["status"] == "ready"
            assert call("create_task_from_source", input_data)["id"] == imported["id"]
            call("create_task_from_source", {**input_data, "title": "Different task"}, error=True)
            detail = call("ui_get_task", {"task_id": imported["id"]})
            assert detail["task"]["source"] == preview["source"]
            assert "<strong>checks</strong>" in detail["task"]["description"]

            launch = {"mode": {"copy": "codex"}, "task_id": imported["id"], "expected_revision": imported["edit_revision"]}
            call("ui_start_agent_task", {**launch, "expected_revision": -1}, error=True)
            thread_id = str(uuid.uuid4())
            link = {"task_id": imported["id"], "launch_id": str(uuid.uuid4()), "thread_id": thread_id}
            call("link_codex_session", link, error=True)
            handoff = call("ui_start_agent_task", launch)
            assert handoff["kind"] == "prompt" and "link_codex_session" in handoff["prompt"]
            with closing(sqlite3.connect(database)) as connection:
                token, = connection.execute("SELECT session_launch_id FROM tasks WHERE id = ?",
                                            (imported["id"],)).fetchone()
            assert token in handoff["prompt"]
            link["launch_id"] = token
            generic = {"launch_id": token, "task_id": imported["id"], "session_url": "file:///private"}
            call("link_agent_session", generic, error=True)
            before_link = call("ui_board_revision", {})
            linked = call("link_codex_session", link)
            assert linked["context"]["session_url"] == f"codex://threads/{thread_id}"
            assert linked["source"]["url"] == chat_url and linked["criteria"] == imported["criteria"]
            assert linked["description"] == imported["description"]
            assert call("ui_board_revision", {}) != before_link
            assert call("link_codex_session", link) == linked
            assert call("link_agent_session", {**generic, "session_url": linked["context"]["session_url"]}) == linked
            call("link_agent_session", {**generic, "session_url": "https://example.org/thread"}, error=True)
            call("link_codex_session", {**link, "thread_id": str(uuid.uuid4())}, error=True)
            call("ui_start_agent_task", {**launch, "expected_revision": linked["edit_revision"]}, error=True)
            assert call("ui_delete_project", {"project_id": project["id"]}) == {"deleted": True}
            assert call("list_projects", {})["items"] == []
            assert "project" not in call("get_task", {"task_id": task_id})["task"]
            assert call("ui_delete_archived_task", {
                "task_id": task_id, "expected_revision": archived["edit_revision"],
            }) == {"deleted": True}
            call("get_task", {"task_id": task_id}, error=True)

            assert tools["ui_update_dependency"]["_meta"]["ui"]["visibility"] == ["app"]
            parent = call("ui_create_task", {
                "title": "Prerequisite parent", "description": "", "criteria": [],
                "placement": {"status": "planned", "priority": "normal"},
            })
            child = call("ui_create_task", {
                "title": "Prerequisite child", "description": "", "criteria": ["Check"],
                "placement": {"status": "ready", "priority": "normal", "parent_task_id": parent["id"]},
            })
            assert call("ui_get_task", {"task_id": child["id"]})["relations"]["parent"]["id"] == parent["id"]
            assert call("ui_search_prerequisites", {"task_id": child["id"], "query": f'#{parent["id"]}'})["items"][0]["id"] == parent["id"]
            relation = {"task_id": child["id"], "blocker_id": parent["id"]}
            call("ui_update_dependency", {**relation, "action": "add"})
            ready = {"status": "ready", "filters": {"query": child["title"]}}
            assert call("list_tasks", ready)["items"] == []
            assert child["id"] not in [row["id"] for row in show("ready")["items"]]
            (blocked,) = call("list_tasks", {**ready, "include_blocked": True})["items"]
            assert blocked["waiting_on"][0]["id"] == parent["id"]
            claim = {"task_id": child["id"], "agent": "Codex", "claim_id": str(uuid.uuid4())}
            call("claim_task", claim, error=True)
            call("ui_start_agent_task", {"mode": {"copy": "cursor"}, "task_id": child["id"], "expected_revision": child["edit_revision"]}, error=True)
            staged = call("ui_advance_task", {"task_id": parent["id"], "expected_revision": parent["edit_revision"], "action": "start"})
            call("ui_advance_task", {"task_id": parent["id"], "expected_revision": staged["edit_revision"], "action": "complete"})
            (available,) = call("list_tasks", ready)["items"]
            assert available["id"] == child["id"] and "waiting_on" not in available
            handoff = call("ui_start_agent_task", {"mode": {"copy": "cursor"}, "task_id": child["id"],
                           "expected_revision": available["edit_revision"], "locale": "zh-CN"})
            assert "领取" in handoff["prompt"] and "CODEX_THREAD_ID" not in handoff["prompt"]
            assert "Cursor" in handoff["prompt"] and "link_agent_session" in handoff["prompt"]
            with closing(sqlite3.connect(database)) as connection:
                token, = connection.execute("SELECT session_launch_id FROM tasks WHERE id = ?", (child["id"],)).fetchone()
            assert token in handoff["prompt"]
            session = {"task_id": child["id"], "launch_id": token, "session_url": "https://example.org/thread/42"}
            call("link_agent_session", {**session, "launch_id": str(uuid.uuid4())}, error=True)
            linked = call("link_agent_session", session)
            assert linked["context"]["session_url"] == session["session_url"]
            assert linked["edit_revision"] == available["edit_revision"] + 1
            claim["agent"] = "Other MCP client"
            assert call("claim_task", claim)["status"] == "in_progress"
            assert call("link_agent_session", session)["agent"] == claim["agent"]

            assert tools["ui_today_snapshot"]["_meta"]["ui"]["visibility"] == ["app"]
            due = call("ui_create_task", {
                "title": "Deadline smoke", "description": "", "criteria": [],
                "placement": {"status": "planned", "priority": "normal", "due_date": "2028-02-29"},
            })
            request_today = {"date": "2028-02-29", "filters": {"query": due["title"]}}
            lanes = {lane["period"]: lane["page"]["items"] for lane in call("ui_today_snapshot", request_today)["lanes"]}
            assert lanes["overdue"] == [] and lanes["due_today"][0]["id"] == due["id"]
            assert tools["ui_week_snapshot"]["_meta"]["ui"]["visibility"] == ["app"]
            week = call("ui_week_snapshot", {**request_today, "date": "2028-03-05"})
            assert [lane["date"] for lane in week["lanes"]] == ["2028-02-29"]
            assert week["lanes"][0]["page"]["items"][0]["id"] == due["id"]
            assert not call("ui_week_snapshot", {**request_today, "date": "2028-03-06"})["lanes"]
            assert tools["ui_calendar_snapshot"]["_meta"]["ui"]["visibility"] == ["app"]
            calendar = call("ui_calendar_snapshot", request_today)
            assert calendar["days"] == [{"date": "2028-02-29", "count": 1}]
            assert calendar["page"]["items"][0]["id"] == due["id"]
            empty_day = call("ui_calendar_snapshot", {**request_today, "date": "2028-02-01"})
            assert empty_day["days"] == calendar["days"] and not empty_day["page"]["items"]
            assert not call("ui_calendar_snapshot", {**request_today, "date": "2028-03-01"})["days"]
            assert call("ui_list_due_tasks", {**request_today, "date": "2028-03-01", "period": "overdue"})["items"][0]["id"] == due["id"]
            edit = {"task_id": due["id"], "expected_revision": due["edit_revision"], "context": {}}
            call("ui_edit_task", {**edit, "schedule": {"due_date": "2027-02-29"}}, error=True)
            cleared = call("ui_edit_task", {**edit, "schedule": {"due_date": None}})
            assert "due_date" not in cleared
            assert not any(lane["page"]["items"] for lane in call("ui_today_snapshot", request_today)["lanes"])

            assert tools["ui_set_today_plan"]["_meta"]["ui"]["visibility"] == ["app"]
            plan = {"task_id": due["id"], "date": request_today["date"], "expected_revision": cleared["edit_revision"]}
            added = call("ui_set_today_plan", {**plan, "planned": True})
            assert due["id"] in [item["id"] for item in show("plan", date=plan["date"])["items"]]
            assert added["planned_date"] == plan["date"] and "due_date" not in added
            home = call("ui_dashboard_snapshot", {**dashboard_date, "pages": {"planned": 1}})
            assert home["planned"]["items"][0]["id"] == due["id"] and home["overdue"]["total"] == 0
            assert not call("ui_week_snapshot", request_today)["lanes"]
            assert not call("ui_calendar_snapshot", request_today)["days"]
            planned_page = call("ui_list_due_tasks", {**request_today, "period": "planned_today"})
            assert [card["id"] for card in planned_page["items"]] == [due["id"]]
            call("ui_set_today_plan", {**plan, "planned": False}, error=True)
            both = call("ui_edit_task", {
                **edit, "expected_revision": added["edit_revision"], "schedule": {"due_date": plan["date"]},
            })
            assert both["planned_date"] == both["due_date"] == plan["date"]
            lanes = {lane["period"]: lane["page"]["items"] for lane in call("ui_today_snapshot", request_today)["lanes"]}
            assert lanes["planned_today"] == lanes["due_today"]
            assert [card["id"] for card in lanes["planned_today"]] == [due["id"]]
            card = lanes["planned_today"][0]
            removed = call("ui_set_today_plan", {**plan, "expected_revision": card["edit_revision"], "planned": False})
            assert "planned_date" not in removed and removed["due_date"] == plan["date"]
            assert not call("ui_list_due_tasks", {**request_today, "period": "planned_today"})["items"]

            hits = call("ui_global_search", {"query": "Deadline smoke", "page": 1})
            assert hits["items"][0]["kind"] == "task" and hits["items"][0]["id"] == due["id"]
            quick_edit = {"task_id": due["id"], "expected_revision": removed["edit_revision"], "changes": {"priority": "high"}}
            changed = call("ui_edit_task_card", quick_edit)
            assert changed["priority"] == "high" and changed["due_date"] == plan["date"]
            call("ui_edit_task_card", quick_edit, error=True)

            assert tools["ui_convert_defect"]["_meta"]["ui"]["visibility"] == ["app"]
            assert tools["report_defect"].get("_meta", {}).get("ui") is None
            report = {
                "agent": "Smoke Agent", "request_id": str(uuid.uuid4()),
                "draft": {"title": "Observed defect", "description": "- **Evidence**: view jumps."},
            }
            defect = call("report_defect", report)
            assert show("defect", id=defect["id"])["status"] == "needs_review"
            assert defect["task_id"] is None and defect["reporting_agent"] == "Smoke Agent"
            home = call("ui_dashboard_snapshot", {"date": "2028-03-01"})
            assert home["defects"]["items"][0]["id"] == defect["id"]
            assert home["overdue"]["items"][0]["id"] == due["id"]
            assert call("report_defect", report)["id"] == defect["id"]
            assert not call("list_tasks", {"status": "planned", "filters": {"query": "Observed defect"}})["items"]
            review = call("ui_get_defect", {"defect_id": defect["id"]})
            assert "<strong>Evidence</strong>" in review["description_html"]
            conversion = {"defect_id": defect["id"], "expected_revision": review["edit_revision"]}
            generated = call("ui_convert_defect", conversion)
            assert generated["status"] == "planned" and generated["defect_id"] == defect["id"]
            assert call("ui_convert_defect", conversion)["id"] == generated["id"]
            assert "converted" not in tools["ui_list_defects"]["inputSchema"]["properties"]
            (converted,) = call("ui_list_defects", {"status": "converted"})["items"]
            assert converted["id"] == defect["id"] and converted["task_id"] == generated["id"]
            assert call("ui_list_defects", {"status": "converted", "query": "observed DEFECT"})["items"] == [converted]
            assert not call("ui_list_defects", {"status": "needs_review", "query": f'#{defect["id"]}'})["items"]

            assert tools["ui_defect_action"]["_meta"]["ui"]["visibility"] == ["app"]
            severity_draft = {"title": "Critical issue", "description": "Crash", "severity": "critical"}
            agent_report = {**report, "request_id": str(uuid.uuid4()), "draft": severity_draft}
            critical = call("report_defect", agent_report)
            assert critical["severity"] == "critical" and critical["status"] == "needs_review"
            assert call("report_defect", agent_report)["id"] == critical["id"]
            call("report_defect", {**agent_report, "draft": {**severity_draft, "severity": "minor"}}, error=True)
            assert [d["id"] for d in call("ui_list_defects", {
                "status": "needs_review", "severity": "critical"
            })["items"]] == [critical["id"]]
            decision = {"defect_id": critical["id"], "expected_revision": critical["edit_revision"]}
            deferred = call("ui_defect_action", {**decision, "action": {"kind": "defer"}})
            assert deferred["status"] == "deferred"
            call("ui_convert_defect", {**decision, "expected_revision": deferred["edit_revision"]}, error=True)
            restored = call("ui_defect_action", {**decision, "expected_revision": deferred["edit_revision"],
                                                  "action": {"kind": "restore"}})
            assert restored["status"] == "needs_review"
            task_args = {"task_id": generated["id"], "expected_revision": generated["edit_revision"]}
            started = call("ui_advance_task", {**task_args, "action": "start"})
            call("ui_advance_task", {**task_args, "expected_revision": started["edit_revision"], "action": "complete"})
            pending_check = call("ui_get_defect", {"defect_id": defect["id"]})
            assert pending_check["status"] == "awaiting_verification"
            linked = {"query": f'#{defect["id"]}'}
            assert not call("ui_list_defects", {**linked, "status": "converted"})["items"]
            (waiting,) = call("ui_list_defects", {**linked, "status": "awaiting_verification"})["items"]
            assert waiting["id"] == defect["id"] and waiting["task_id"] == generated["id"]
            assert call("ui_list_defects", linked)["items"] == [waiting]
            closed = call("ui_defect_action", {"defect_id": defect["id"], "expected_revision": pending_check["edit_revision"],
                                               "action": {"kind": "verify"}})
            assert closed["status"] == "closed" and closed["task_id"] == generated["id"]

            scoped = call("ui_create_project", {"name": "Project details", "notes": ""})
            scope = {"project_id": scoped["id"]}
            pending = call("ui_create_defect", {"draft": {**scope, "title": "Pending", "description": ""}})
            linked = call("ui_create_defect", {"draft": {**scope, "title": "Linked", "description": ""}})
            task = call("ui_convert_defect", {"defect_id": linked["id"], "expected_revision": linked["edit_revision"]})
            page = call("ui_project_snapshot", scope)
            assert page["project"]["task_count"] == 1 and page["defect_count"] == 2
            assert [item["id"] for item in page["tasks"]["items"]] == [task["id"]]
            assert [item["id"] for item in page["defects"]["items"]] == [linked["id"], pending["id"]]
            older = call("ui_project_snapshot", {**scope, "before_defect": linked["id"]})
            assert older["tasks"] == page["tasks"] and older["defects"]["items"] == page["defects"]["items"][1:]
            for index in range(12):
                draft = {**scope, "title": f"Project fixture {index}", "description": ""}
                call("ui_create_task", {**draft, "criteria": [], "placement": {"status": "planned", "priority": "normal"}})
                call("ui_create_defect", {"draft": draft})
            first = call("ui_project_snapshot", scope)
            assert first["project"]["task_count"] == 13 and first["defect_count"] == 14
            for column in ("tasks", "defects"):
                items = first[column]["items"]
                assert len(items) == 12 and all(item["project_id"] == scoped["id"] for item in items)
                assert first[column]["next_before_id"] == items[-1]["id"]
            next_tasks = call("ui_project_snapshot", {**scope, "before_task": first["tasks"]["next_before_id"]})
            assert next_tasks["tasks"] == page["tasks"] and next_tasks["defects"] == first["defects"]
            next_defects = call("ui_project_snapshot", {**scope, "before_defect": first["defects"]["next_before_id"]})
            assert next_defects["tasks"] == first["tasks"] and next_defects["defects"] == page["defects"]
            overview = next(item for item in call("ui_board_snapshot", {})["projects"] if item["id"] == scoped["id"])
            assert overview["unfinished_count"] == 13 and overview["pending_defect_count"] == 13
            assert overview["overdue_count"] == 0
            filters = {"task_query": "link", "task_status": "planned", "priority": "normal",
                       "defect_query": f"#{pending['id']}", "defect_status": "needs_review"}
            matches = call("ui_project_snapshot", {**scope, "filters": filters})
            assert matches["task_count"] == matches["defect_count"] == 1
            assert matches["tasks"] == page["tasks"] and matches["defects"] == older["defects"]
            none = call("ui_project_snapshot", {**scope, "filters": {**filters, "priority": "high"}})
            assert none["task_count"] == 0 and not none["tasks"]["items"]
            assert none["defects"] == matches["defects"]
            call("ui_project_snapshot", {**scope, "filters": {"task_query": "x" * 161}}, error=True)
            call("ui_project_snapshot", {"project_id": scoped["id"] + 1}, error=True)
            screenshot = {"name": "截图.png", "data": encoded}
            log = {"name": "trace.log", "data": base64.b64encode(b"trace").decode("ascii")}
            draft = {"title": "Evidence", "description": "Sample"}
            report = call("ui_create_defect", {"draft": draft, "attachments": {"add": [screenshot], "remove": []}})
            (image,) = report["attachments"]
            assert image["size"] == len(png) and image["name"] == screenshot["name"] and "data" not in image
            report = call("ui_edit_defect", {"defect_id": report["id"], "expected_revision": report["edit_revision"],
                                             "draft": draft, "attachments": {"add": [log], "remove": []}})
            task = call("ui_convert_defect", {"defect_id": report["id"], "expected_revision": report["edit_revision"]})
            assert call("ui_get_task", {"task_id": task["id"]})["attachments"] == report["attachments"]
            assert call("ui_read_attachment", {"attachment_id": image["id"], "limit": len(png)})["data"] == encoded
            own = call("ui_create_task", {**draft, "criteria": ["Check"], "attachments": {"add": [log], "remove": []}})
            (record,) = call("ui_get_task", {"task_id": own["id"]})["attachments"]
            edit = {"task_id": own["id"], "expected_revision": own["edit_revision"], "context": {}}
            call("ui_edit_task", {**edit, "attachments": {"add": [], "remove": [image["id"]]}}, error=True)
            call("ui_edit_task", {**edit, "attachments": {"add": [screenshot], "remove": [record["id"]]}})
            call("ui_read_attachment", {"attachment_id": record["id"], "limit": record["size"]}, error=True)
            (replacement,) = call("ui_get_task", {"task_id": own["id"]})["attachments"]
            assert replacement["name"] == screenshot["name"] and replacement["defect_id"] is None
            linked = call("ui_get_defect", {"defect_id": report["id"]})
            updated = call("ui_edit_defect", {"defect_id": linked["id"], "expected_revision": linked["edit_revision"],
                                             "draft": {**draft, "title": "New evidence", "severity": "major"}})
            assert updated["task_id"] == task["id"] and updated["status"] == "converted"
            edits = call("ui_edit_history", {"target": {"defect": linked["id"]}})["items"]
            assert edits[0]["changes"][0]["after"] == "New evidence"
            assert edits[1]["changes"][0]["field"] == "attachments"

            claim = {"task_id": own["id"], "claim_id": str(uuid.uuid4())}
            claimed = call("claim_task", {**claim, "agent": "Codex"})
            new_draft = {"title": "Updated", "description": "**New**", "criteria": ["Updated check"]}
            updated = call("ui_edit_task", {**edit, "expected_revision": claimed["edit_revision"], "draft": new_draft})
            change = call("get_task", {"task_id": own["id"]})["requirements_change"]
            assert change["fields"] == ["title", "description", "criteria"]
            check = {**claim, "request_id": str(uuid.uuid4()), "verification": verification}
            call("record_verification", check, error=True)
            passed = call("record_verification", {**check, "requirements_change_id": change["id"]})
            assert passed["status"] == "in_review"
            returned = call("ui_edit_task", {**edit, "expected_revision": updated["edit_revision"],
                                            "draft": {**draft, "criteria": ["Recheck"]}})
            assert returned["status"] == "ready" and returned["agent"] is None
            snapshot = call("get_task", {"task_id": own["id"]})["latest_verification"]
            assert snapshot["verification_brief"] == {"title": "Updated", "description": "**New**"}
            assert snapshot["verification_criteria"] == ["Updated check"]
            rendered = call("ui_get_task", {"task_id": own["id"]})["latest_verification"]
            assert "<strong>New</strong>" in rendered["verification_description_html"]
            edits = call("ui_edit_history", {"target": {"task": own["id"]}})["items"]
            assert len(edits) == 3 and edits[1]["id"] == change["id"]
            batch = {"tasks": [{"task_id": own["id"], "expected_revision": returned["edit_revision"]}],
                     "action": {"kind": "set_priority", "priority": "low" if returned["priority"] == "high" else "high"}}
            assert call("ui_batch_tasks", {"batch": batch})["changed"] == 1
            call("ui_batch_tasks", {"batch": batch}, error=True)
            assert set(call("ui_board_snapshot", {})["pending"]) == {"review", "defects"}
            tagged = call("ui_create_task", {"title": "Tag check", "description": "", "criteria": [],
                          "placement": {"status": "planned", "priority": "normal", "tags": [" UI ", "ui", "前端"]}})
            assert tagged["tags"] == ["UI", "前端"]
            filtered = call("ui_board_snapshot", {"status": "planned", "filters": {"tag": "ui"}})
            assert [task["id"] for task in filtered["lanes"][0]["page"]["items"]] == [tagged["id"]]
            tag_edit = {"task_id": tagged["id"], "expected_revision": tagged["edit_revision"], "context": {}}
            assert call("ui_edit_task", {**tag_edit, "tags": []})["tags"] == []
            reopened = call("ui_defect_action", {"defect_id": closed["id"], "expected_revision": closed["edit_revision"],
                                                 "action": {"kind": "reopen", "reason": "Failure reproduced"}})
            assert reopened["status"] == "converted" and reopened["task_id"] == closed["task_id"]
            check_planning(call, tools)
            # A host that cannot ask a human must never perform a destructive operation.
            target = call("create_project", {"name": "No confirmation support"})
            call("delete_project", {"project_id": target["id"], "expected_updated_at": target["updated_at"]}, error=True)
            assert call("get_project", {"project_id": target["id"]})["project"]["name"] == target["name"]
        finally:
            server.stdin.close()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                raise


if __name__ == "__main__":
    executable = sys.argv[1] if len(sys.argv) == 2 else "target/debug/signoff-mcp"
    with tempfile.TemporaryDirectory(prefix="signoff-mcp-") as directory:
        smoke(executable, directory)
        smoke(executable, directory, live_ui=True)
    with tempfile.TemporaryDirectory(prefix="signoff-management-") as directory:
        smoke(executable, directory, management=True)
    print("MCP smoke test passed.")
