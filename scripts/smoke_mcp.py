#!/usr/bin/env python3
"""Exercise the installed stdio entrypoint with a scratch database."""
import base64
import hashlib
from mcp_client import client, signed_call, timeline
from contextlib import closing
import json
import pathlib
import sqlite3
import sys
import tempfile
import uuid
from smoke_git import check_agent_git, check_git_links
from smoke_evidence import check_defect_retest, check_evidence, check_grouped_evidence
from smoke_prompts import check_prompts
from smoke_projects import check_board_health, check_project_setup, check_watchlist, check_watch_sync, check_watch_links, check_watch_remote, check_watch_decisions, check_watch_contributions
from smoke_management import check_management, check_planning, check_task_batches
from smoke_agents import check_handoff_summary, check_progress_checklist, check_agent_status, check_agent_transfer, check_inbox, check_mcp_audit, check_task_changes, check_review_receipts


def check_discovery(request, tools):
    uri = "signoff://board/tools"
    template = uri + "/{name}"
    index, = [r for r in request("resources/list")["resources"] if r["uri"] == uri]
    for name in ("get_task", "get_resume_context", "check_task_changes"):
        assert name in index["description"] and name in tools
    assert "since=change_cursor" in index["description"]
    assert "resume_cursor" in tools["get_resume_context"]["description"]
    assert "changes.has_more" in tools["get_task"]["description"]
    assert template in {r["uriTemplate"] for r in request("resources/templates/list")["resourceTemplates"]}

    def read(url):
        entry, = request("resources/read", {"uri": url})["contents"]
        assert entry["mimeType"] == "application/json" and entry["uri"] == url
        return json.loads(entry["text"])

    names = sorted(name for name, tool in tools.items()
                   if "model" in tool.get("_meta", {}).get("ui", {}).get("visibility", ["model"]))
    assert read(uri) == {"names": names, "uriTemplate": template}
    assert {"show_card", "get_task", "claim_task", "record_verification"} <= set(names)
    assert not any(name.startswith("ui_") for name in names)
    for name in names:
        assert read(template.format(name=name)) == tools[name]
    for name in (set(tools) - set(names)) | {"", "unknown", "get_task/other", "get_task?extra"}:
        request("resources/read", {"uri": template.format(name=name)}, error_code=-32002)


def check_request_capabilities(binary, database):
    with client(binary, database, stateless=True) as (request, call):
        tools = {tool["name"]: tool for tool in request("tools/list")["tools"]}
        assert "ui_board_source" in tools
        assert tools["ui_board_source"]["_meta"]["ui"]["visibility"] == ["app"]
        assert "registerSignoffBoard" in call("ui_board_source", {})["html"]
        assert call("ui_board_revision", {}) is not None
        request("tools/call", {"name": "ui_board_revision", "arguments": {}}, error_code=-32600)

        # Capabilities belong to one request, even on a previously interactive transport.
        plain = {"io.modelcontextprotocol/clientCapabilities": {}}
        listed = {t["name"]: t for t in request("tools/list", {"_meta": plain})["tools"]}
        assert not any(name.startswith("ui_") for name in listed)
        assert listed["open_board"]["icons"] == tools["open_board"]["icons"]
        assert "icons" not in listed["show_card"]
        request("tools/call", {"name": "ui_board_source", "arguments": {}, "_meta": plain}, error_code=-32600)


def smoke(binary, directory, *, live_ui=False, management=False):
    database = pathlib.Path(directory) / "board.sqlite3"
    source = None
    if live_ui:
        source = pathlib.Path(directory) / "board.html"
        first = '<h1>First edit</h1>'
        second = '<h1>Second edit</h1>'
        source.write_text(first, encoding="utf-8")
    with client(binary, database, source=source, management=management) as (request, call):
        tools = {tool["name"]: tool for tool in request("tools/list")["tools"]}
        check_discovery(request, tools)
        if not live_ui:
            with client(binary, database, apps=False, management=True) as (plain, _):
                plain_tools = {t["name"]: t for t in plain("tools/list")["tools"]}
                check_discovery(plain, plain_tools)
                assert tools["show_card"]["icons"] == tools["open_board"]["icons"]
                expected = {k: tool for k, tool in tools.items() if not k.startswith("ui_")}
                expected["show_card"] = {k: v for k, v in tools["show_card"].items() if k != "icons"}
                assert plain_tools["open_board"]["icons"] == tools["open_board"]["icons"]
                assert plain_tools == expected
                for name in ("ui_board_source", "ui_review_task", "ui_backup", "ui_plan", "ui_manage_prompt"):
                    plain("tools/call", {"name": name, "arguments": {}}, error_code=-32600)
        ui_detail = tools["ui_get_task"]["inputSchema"]["properties"]["payload"]["contentSchema"]
        assert set(ui_detail["properties"]) == {
            "task_id", "before_event_id", "activity_pages", "verification_pages",
        }
        assert ui_detail["required"] == ["task_id"]
        assert set(tools["get_task"]["inputSchema"]["properties"]) == {"task_id", "compact", "since", "before_event_id"}
        for name in ("get_task", "update_progress", "record_verification"):
            assert {"compact", "since"} <= tools[name]["inputSchema"]["properties"].keys()
        schema = tools["record_verification"]["inputSchema"]["$defs"]
        assert "checks" in schema["Verification"]["required"]
        assert all("evidence" in check["required"] for check in schema["CriterionResult"]["anyOf"])
        assert not {"dependencies", "outstanding_issues"}.intersection(schema["GitDelivery"]["required"])
        assert tools["open_board"]["title"] == "验收看板"
        board = tools["open_board"]["_meta"]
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
        for name in tools:
            if name.startswith("ui_") and name != "ui_board_source":
                request("tools/call", {"name": name, "arguments": {}}, error_code=-32600)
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
        assert tools["get_work_report"]["_meta"]["ui"]["visibility"] == ["model", "app"]
        call("get_work_report", {"date": "2028-02-30", "period": "day"}, error=True)
        dashboard_date = {"date": "2028-02-29"}
        call("ui_dashboard_snapshot", {"date": "2028-02-30"}, error=True)
        assert tools["ui_task_transfer"]["_meta"]["ui"]["visibility"] == ["app"]
        transfer_file = {"format": "markdown", "text": "- [ ] Preview only", "destination": "unassigned"}
        transfer_preview = call("ui_task_transfer", {"action": {"kind": "preview", "file": transfer_file}})
        assert transfer_preview["rows"][0]["title"] == "Preview only"
        call("ui_task_transfer", {"action": {"kind": "import", "file": transfer_file, "token": "stale"}}, error=True)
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
        assert tools["ui_transfer_agent_task"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_start_agent_task"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_create_project"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_list_watch_items"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_update_watch_links"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["list_watch_links"]["_meta"]["ui"]["visibility"] == ["model", "app"]
        assert tools["ui_watch_summary"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_watch_history"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_update_watchlist"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_project_snapshot"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_update_project"]["_meta"]["ui"]["visibility"] == ["app"]
        assert tools["ui_delete_project"]["_meta"]["ui"]["visibility"] == ["app"]
        assert "list_projects" in tools
        assert "link_codex_session" in tools and "link_agent_session" in tools
        assert "ui_agent_setup" not in tools
        assert "ui_mcp_diagnostics" not in tools
        assert "create_task_from_source" in tools
        resources = {r["uri"] for r in request("resources/list")["resources"]}
        uri = board["ui"]["resourceUri"]
        card_uri = tools["show_card"]["_meta"]["ui"]["resourceUri"]
        # These are the exact addresses saved by V1 hosts, independent of the running build.
        assert uri == "ui://signoff-board/board.html?v=ZCYCUD3wmMKTBXDDsv061CumTKzsccEf8TapipvXAMY"
        assert card_uri == "ui://signoff-board/card.html?v=gelG72Qy4UwAAxbxSCKu7YXBt4ucwUFRlvyu9qVZzEo"
        assert {url for url in resources if url.startswith("ui://")} == {uri, card_uri}
        assert tools["show_card"]["_meta"] == {"ui": {"resourceUri": card_uri}}
        inline = request("resources/read", {"uri": card_uri})["contents"][0]
        assert inline["mimeType"] == "text/html;profile=mcp-app"
        assert inline["uri"] == card_uri and "<html data-inline" in inline["text"]
        assert "ui/notifications/tool-result" in inline["text"]
        assert "__TAURI_SCRIPT_NONCE__" not in inline["text"]
        for name in ("ui_editor_options", "ui_project_overview", "ui_card_task"):
            assert tools[name]["_meta"]["ui"]["visibility"] == ["app"]
        resource = request("resources/read", {"uri": uri})["contents"][0]
        assert resource["uri"] == uri
        assert "<html data-inline" not in resource["text"]
        assert resource["mimeType"] == "text/html;profile=mcp-app"
        assert "ui_board_source" in resource["text"] and "tools/call" in resource["text"]
        for page in (resource, inline):
            # A host may keep running the original V1 shell. Review protocol changes for V2.
            base, version = page["uri"].split("?v=")
            digest = hashlib.sha256(page["text"].encode()).digest()
            assert base64.urlsafe_b64encode(digest).decode().rstrip("=") == version
            for unknown in (base, base + "?v=" + "A" * 43, base + "?v=bad"):
                request("resources/read", {"uri": unknown}, error_code=-32002)

        if management:
            check_management(call, tools, encoded, database)
            check_evidence(call, request, encoded, database)
            check_agent_git(call, directory, database)
            check_project_setup(call, directory, database)
            check_watchlist(call, database)
            check_watch_sync(call)
            check_watch_links(call)
            check_watch_remote(call)
            check_watch_decisions(call)
            check_watch_contributions(call)
            check_prompts(call, tools)
            check_grouped_evidence(call, request)
            check_board_health(call, database)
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
        assert show("queue")["total"] == 0
        assert call("check_board_health", {})["findings"] == []
        call("check_board_health", {"page": 0}, error=True)
        assert show("agent_status")["activity"] == {}
        card_request = show("new_task", sentence="Investigate #menu")
        assert card_request["requires_confirmation"]
        card_id = card_request["request_id"]
        assert uuid.UUID(card_id).version == 4 and show("new_task")["request_id"] != card_id
        assert call("ui_card_task", {"request_id": card_id})["task_id"] is None
        for invalid in ("  ", "a\nb", "x" * 1001):
            call("show_card", {"card": {"kind": "new_task", "sentence": invalid}}, error=True)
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
        archived_personal = call("ui_archive_task", {**advance, "expected_revision": completed["edit_revision"]})
        call("ui_advance_task", {**advance, "expected_revision": archived_personal["edit_revision"], "action": "reopen"}, error=True)
        restored_personal = call("ui_unarchive_task", {**advance, "expected_revision": archived_personal["edit_revision"]})
        reopened = call("ui_advance_task", {**advance, "expected_revision": restored_personal["edit_revision"], "action": "reopen"})
        assert reopened["status"] == "planned"
        key = {"task_id": personal["id"]}
        before = call("ui_get_task", key)["events"]["items"]
        assert [event["kind"] for event in before[:2]] == ["reopened", "manual_completed"]
        cancel = {**key, "expected_revision": reopened["edit_revision"],
                  "action": {"cancel": {"reason": "Use **another** plan", "expected_event_id": before[0]["id"]}}}
        canceled = call("ui_advance_task", cancel)
        assert canceled["status"] == "canceled" and canceled["archived_at"]
        call("ui_advance_task", cancel, error=True)
        event = call("ui_get_task", key)["events"]["items"][0]
        assert event["kind"] == "canceled" and "<strong>another</strong>" in event["note"]
        assert call("ui_list_archived", {})["items"][0]["status"] == "canceled"
        call("ui_unarchive_task", {**key, "expected_revision": canceled["edit_revision"]}, error=True)
        initial_revision = call("ui_board_revision", {})

        description = "- Check transport.\n- Read [the report](https://example.com/report)."
        original_criteria = ["Check **transport** with `curl`."]
        original_criteria_html = ["Check <strong>transport</strong> with <code>curl</code>."]
        preview = call("ui_preview_markdown", {"source": description})
        call("ui_preview_markdown", {"source": "x" * 16_001}, error=True)
        assert preview["checklist"] == []
        kinds = ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"]
        alerts = "\n\n".join(f"> [!{kind}]\n> **Read**\n> - [ ] example" for kind in kinds)
        alerts += "\n\n> normal\n\n```md\n> [!WARNING]\n```\n\n<script>alert(1)</script>"
        refs = call("ui_preview_markdown", {"source": "Cite[^signoff-boot]\n\n[^signoff-boot]:\n    - [ ] Quote"})
        assert 'id="sb-note-1"' in refs["html"] and 'href="#sb-note-1"' in refs["html"]
        assert refs["checklist"] == [None] and "signoff-boot" not in refs["html"]
        for name in ("ui_record_label", "ui_diagram_source"):
            assert tools[name]["_meta"]["ui"]["visibility"] == ["app"]
        for bad in ("signoff://task/0", "signoff://task/01", "signoff://defect/-1", "signoff://attachment/2?download"):
            call("ui_record_label", {"target": bad}, error=True)
            assert "href" not in call("ui_preview_markdown", {"source": f"[name]({bad})"})["html"]
        call("ui_diagram_source", {"offset": 9_000_000}, error=True)
        blocks = call("ui_preview_markdown", {"source": alerts})
        assert blocks["checklist"] == [None] * len(kinds)
        for kind in kinds:
            assert blocks["html"].count(f'class="markdown-alert-{kind.lower()}"') == 1
        assert "<blockquote>\n<p>normal" in blocks["html"] and "[!WARNING]" in blocks["html"]
        assert "<script>" not in blocks["html"] and "<strong>Read</strong>" in blocks["html"]
        source = ("测试 👋\n\n- [ ] 重复\n  - [X] 重复\n\n> - [ ] 引用\n\n"
                  "```md\n- [x] 示例\n```\n\n1.   [ ] 重复\n\n<input type=checkbox>")
        rendered = call("ui_preview_markdown", {"source": source})
        markers = rendered["checklist"]
        assert len(markers) == 4 and markers[2] is None
        assert rendered["html"].count('type="checkbox"') == 4
        assert "<input type=checkbox>" not in rendered["html"]
        for index, pos in [(0, source.index("[ ]")), (1, source.index("[X]")), (3, source.rindex("[ ]"))]:
            assert markers[index] == {
                "offset": len(source[:pos].encode("utf-16-le")) // 2,
                "checked": "[X]" if index == 1 else "[x]", "unchecked": "[ ]"}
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
            "project_id": project["id"], "expected_updated_at": project["updated_at"],
            "name": "Smoke Board",
            "repository": "https://github.com/example/smoke",
            "default_branch": "main",
            "notes": "**Updated** notes.",
        })
        assert updated_project["name"] == "Smoke Board"
        assert call("get_project", {"project_id": project["id"]})["project"]["notes"] == "**Updated** notes."
        choices = call("list_projects", {"compact": True})["items"]
        assert {"id": project["id"], "name": "Smoke Board", "archived": False} in choices
        project_html = call("ui_project_snapshot", {"project_id": project["id"]})["notes_html"]
        assert "<strong>Updated</strong>" in project_html
        assert call("ui_project_overview", {"project_id": project["id"]})["notes_excerpt"] == "Updated notes."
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
        for view in ("report", "queue", "agent"):
            selected = call("ui_dashboard_snapshot", {**dashboard_date, "pages": {"view": view}})
            for group in ("agent", "review", "interrupted", "planned", "overdue", "defects"):
                assert selected[group]["total"] == running[group]["total"]
            assert selected["agent"]["items"] == (running["agent"]["items"] if view == "agent" else [])
            if view != "agent":
                assert not selected["activity"]
        assert running["projects"][0]["id"] == project["id"]
        before_progress = call("ui_board_revision", {})
        progress = {**claim, "request_id": str(uuid.uuid4()),
                    "note": "Ran acceptance checks.\n\n```sh\ncargo test\n```"}
        full = call("update_progress", progress)
        assert call("update_progress", {**progress, "compact": True}) == {
            key: full[key] for key in ("id", "status", "edit_revision")
        }
        assert call("ui_board_revision", {}) != before_progress
        verification = {
            "summary": "**Acceptance check passed.**",
            "files": ["src/lib.rs"], "commits": ["abc1234"], "tests": ["`cargo test` **passed**"],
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
        compact = call("get_task", {"task_id": task_id, "compact": True})
        assert compact["latest_verification"]["verification"] == raw["latest_verification"]["verification"]
        assert "events" not in compact and "comments" not in compact
        older = {"task_id": task_id, "before_event_id": raw["latest_verification"]["id"]}
        assert call("get_task", {**older, "compact": True}) == call("get_task", older)["events"]
        rendered = call("ui_get_task", {"task_id": task_id})
        assert rendered["task"]["description"] == preview["html"]
        assert rendered["project_notes_html"] == project_html
        assert "<code>cargo test</code> <strong>passed</strong>" in rendered["latest_verification"]["tests_html"][0]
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
        call("add_task_comment", {"task_id": task_id, "request_id": str(uuid.uuid4()),
                                 "agent": "Codex", "body": "Follow-up", "reference": {"event": latest["id"]}})
        discussion = call("get_task", {"task_id": task_id})
        assert discussion["comments"]["items"][0]["reference"]["target"] == {"event": latest["id"]}
        for field in ("task", "events", "latest_verification"):
            assert discussion[field] == raw[field]
        pending = call("list_tasks", {"status": "in_review"})["items"][0]
        assert pending["submitted_for_review_at"] == latest["created_at"]
        review_lane = next(lane for lane in call("ui_board_snapshot", {})["lanes"] if lane["status"] == "in_review")
        assert review_lane["page"]["items"][0] == pending
        waiting = call("ui_dashboard_snapshot", dashboard_date)
        assert waiting["review"]["items"] == [pending] and waiting["agent"]["total"] == 0
        status = show("agent_status")
        assert status == {key: waiting[key] for key in ("review", "agent", "interrupted", "activity",
                                                        "running", "exceptions", "waiting_input")}
        decision_key = show("review", id=task_id)["decision_key"]
        assert [row["decision_key"] for row in show("queue")["items"]].count(decision_key) == 1

        call("ui_review_task", {
            "task_id": task_id, "verification_id": latest["id"],
            "decision": "return", "note": "Please include **fresh evidence**.",
        })
        returned = call("get_task", {"task_id": task_id})
        assert returned["task"]["status"] == "ready"
        assert returned["task"]["context"]["session_url"] == working_chat
        assert returned["latest_return"]["note"] == "Please include **fresh evidence**."
        compact = call("get_task", {"task_id": task_id, "compact": True})
        assert compact["latest_return"] == {"id": returned["latest_return"]["id"]}
        assert compact["return_items"] == returned["return_items"]
        resume = call("get_resume_context", {"task_id": task_id})
        assert resume["next_step"] == "claim_task" and resume["return_items"] == returned["return_items"]
        assert resume["latest_return"]["id"] == returned["latest_return"]["id"]
        interrupted = call("ui_dashboard_snapshot", dashboard_date)
        assert interrupted["interrupted"]["items"][0]["id"] == task_id
        assert interrupted["activity"][str(task_id)]["kind"] == "returned"
        follow = call("list_follow_ups", {"project_id": project["id"]})
        item = next(row for row in follow["items"] if row["id"] == task_id)
        assert item["reason"] == "returned" and item["feedback_preview"] == returned["latest_return"]["note"]
        assert "claim_id" not in item and "launch_id" not in item
        assert interrupted["activity"][str(task_id)]["agent"] == "Codex"
        queue = show("queue")["items"]
        assert all(row["decision_key"] != decision_key for row in queue)
        assert queue[0]["attention"] and queue[0]["kind"] == "interrupted"
        assert "fresh evidence" in queue[0]["preview"]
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
        assert all(event["kind"] != "returned" for event in timeline(current))
        assert "<strong>fresh evidence</strong>" in current["latest_return"]["note"]

        assert returned["return_items"] == ["Please include **fresh evidence**."]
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

        response = {"return_id": returned["latest_return"]["id"], "item": 1, "addressed": True,
                    "note": "Added **fresh evidence**.", "criterion": 1}
        revision = {**verification, "responses": [response]}
        passed = call("record_verification", {
            **new_claim, "request_id": str(uuid.uuid4()), "verification": revision,
        })
        comparison = show("review", id=task_id)
        assert comparison["comparison"]["baseline_id"] == history_ids[0]
        assert comparison["return_items"] == returned["return_items"]
        assert comparison["responses"] == [response]
        call("ui_review_task", {"task_id": task_id, "verification_id": passed["latest_verification_id"],
                                "decision": "approve_and_close", "note": ""}, error=True)
        assert passed["context"]["session_url"] == working_chat
        assert "unanswered_items" not in passed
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
        assert expanded["comparison"] == comparison["comparison"]
        assert "<strong>fresh evidence</strong>" in expanded["latest_verification"]["verification"]["responses"][0]["note"]
        assert any(event["kind"] == "returned" for event in timeline(expanded))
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

        cursor = call("get_resume_context", {"task_id": task_id})["change_cursor"]
        approval = {"task_id": task_id, "verification_id": passed["latest_verification_id"],
                    "decision": "approve", "note": "Reviewed."}
        session = request("tools/call", {"name": "ui_board_source", "arguments": {}})["_meta"]["signoff-board/ui-session"]
        with client(binary, database) as (other, _):
            foreign = other("tools/call", {"name": "ui_board_source", "arguments": {}})["_meta"]
        review = signed_call(session, "ui_review_task", approval)
        assert session not in json.dumps(review)
        for invalid in (
            signed_call(foreign["signoff-board/ui-session"], "ui_review_task", approval),
            signed_call(session, "ui_review_task", approval, issued_at=0),
            {**review, "name": "ui_board_revision"},
            {**review, "arguments": {**review["arguments"], "payload": json.dumps({**approval, "note": "Changed"})}},
            {**review, "arguments": {**review["arguments"], "nonce": str(uuid.uuid4())}},
        ):
            request("tools/call", invalid, error_code=-32600)
        for params in ({"arguments": approval}, {"arguments": {**approval, "_meta": foreign, "confirm": True}},
                       {"arguments": approval, "_meta": foreign}):
            request("tools/call", {"name": "ui_review_task", **params}, error_code=-32600)
        assert call("get_task", {"task_id": task_id})["task"]["status"] == "in_review"
        assert not request("tools/call", review).get("isError")
        request("tools/call", review, error_code=-32600)
        assert call("get_task", {"task_id": task_id})["task"]["status"] == "done"
        assert call("get_resume_context", {"task_id": task_id})["next_step"] == "closed"
        decision, = call("check_task_changes", {"task_id": task_id, "since": cursor})["notices"]
        assert decision["action"] == "stop_after_approval" and decision["preview"] == "Reviewed."
        call("ui_archive_task", {"task_id": release_task, "expected_revision": call("get_task", {"task_id": release_task})["task"]["edit_revision"]}, error=True)
        revision_before_archive = call("ui_board_revision", {})
        archive_request = {"task_id": task_id, "expected_revision": call("get_task", {"task_id": task_id})["task"]["edit_revision"]}
        archived = call("ui_archive_task", archive_request)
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
        with closing(sqlite3.connect(database)) as db:
            event_ids = [row[0] for row in db.execute(
                "SELECT id FROM task_events WHERE task_id=? ORDER BY id DESC", (task_id,))]
            day, = db.execute("SELECT date(created_at,'localtime') FROM task_events WHERE task_id=? "
                              "AND kind='approved' ORDER BY id DESC LIMIT 1", (task_id,)).fetchone()
        query = {"period": "week", "date": day, "project_id": project["id"], "locale": "zh-CN"}
        facts = call("get_work_report", query)
        work = call("get_work_report", {**query, "include_markdown": True})
        assert "markdown" not in facts and facts["items"] == work["items"]
        entry = next(item for item in work["items"] if item["kind"] == "task" and item["id"] == task_id)
        assert entry["completed"] and entry["review_note"] == "Reviewed."
        codex = next(row for row in work["agent_performance"] if row["agent"] == "Codex")
        assert codex["completed"] == 1 and codex["timed_rounds"] == 1
        assert codex["average_delivery_seconds"] >= 0 and "Agent 效能统计" in work["markdown"]
        assert entry["resource_uri"] in work["markdown"] and "开发周报" in work["markdown"]
        source, = request("resources/read", {"uri": entry["resource_uri"]})["contents"]
        cited = json.loads(source["text"])
        assert cited["task"]["id"] == task_id
        for shared in (cited, archived_detail, call("get_task", {"task_id": task_id}), call("ui_get_task", {"task_id": task_id})):
            assert shared["latest_verification"]["id"] == passed["latest_verification_id"]
            assert shared["latest_verification"] in timeline(shared)
            before = shared["events"]["next_before_id"]
            assert shared["event_order"] == [i for i in event_ids if before is None or i >= before]
            assert all(event["id"] != shared["latest_verification"]["id"] for event in shared["events"]["items"])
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
        call("ui_archive_task", archive_request, error=True)
        archived = call("ui_archive_task", {"task_id": task_id, "expected_revision": restored["edit_revision"]})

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
        assert "Markdown" in handoff["prompt"]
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
        assert call("ui_delete_project", {"project_id": project["id"], "expected_updated_at": updated_project["updated_at"]}) == {"deleted": True}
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
        assert call("get_resume_context", {"task_id": parent["id"]})["next_step"] == "await_planning"
        context = call("get_resume_context", {"task_id": child["id"]})
        assert context["next_step"] == "resolve_prerequisites"
        assert [item["id"] for item in context["blockers"]] == [parent["id"]]

        def child_follow_up():
            page = call("list_follow_ups", {})
            return next((r for r in page["items"] if r["id"] == child["id"]), None)

        assert child_follow_up() is None
        assert tools["get_task_graph"]["_meta"]["ui"]["visibility"] == ["model", "app"]
        graph = call("get_task_graph", {"task_id": parent["id"]})
        assert graph["critical"] == [{"task_id": parent["id"], "affected": 1}]
        assert graph["tasks"][1]["parent_id"] == parent["id"]
        assert graph["tasks"][1]["prerequisite_ids"] == [parent["id"]]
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
        unblocked = call("get_resume_context", {"task_id": child["id"], "since": context["resume_cursor"]})
        assert unblocked["changes"]["blockers"] == [] and unblocked["next_step"] == "claim_task"
        (available,) = call("list_tasks", ready)["items"]
        assert available["id"] == child["id"] and "waiting_on" not in available
        follow = child_follow_up()
        assert follow["reason"] == "unblocked" and follow["last_blocker_id"] == parent["id"]
        assert follow["unblock_reason"] == "completed"
        handoff = call("ui_start_agent_task", {"mode": {"copy": "cursor"}, "task_id": child["id"],
                       "expected_revision": available["edit_revision"], "locale": "zh-CN"})
        assert "领取" in handoff["prompt"] and "CODEX_THREAD_ID" not in handoff["prompt"]
        assert child_follow_up() is None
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
        (day,) = calendar["days"]
        marker = {"id": due["id"], "title": due["title"], "count": 1, "edit_revision": due["edit_revision"]}
        assert day == {"date": "2028-02-29", "due": marker, "planned": None}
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
        planned = call("ui_calendar_snapshot", request_today)
        assert planned["days"] == [{"date": plan["date"], "due": None,
                                    "planned": {**marker, "edit_revision": added["edit_revision"]}}]
        assert [task["id"] for task in planned["page"]["items"]] == [due["id"]]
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
        inputs = tools["ui_list_defects"]["inputSchema"]["properties"]["payload"]["contentSchema"]
        assert "converted" not in inputs["properties"]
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
        verify = show("verify_defect", id=defect["id"])
        assert verify["edit_revision"] == pending_check["edit_revision"]
        assert verify["task_id"] == generated["id"]
        queue = show("queue")["items"]
        assert len({row["decision_key"] for row in queue}) == len(queue)
        keys = [row["decision_key"] for row in queue]
        assert keys.index(show("defect", id=critical["id"])["decision_key"]) < keys.index(verify["decision_key"])
        call("ui_defect_action", {"defect_id": defect["id"], "expected_revision": verify["edit_revision"],
                                  "action": {"kind": "return", "reason": " "}}, error=True)
        linked = {"query": f'#{defect["id"]}'}
        assert not call("ui_list_defects", {**linked, "status": "converted"})["items"]
        (waiting,) = call("ui_list_defects", {**linked, "status": "awaiting_verification"})["items"]
        assert waiting["id"] == defect["id"] and waiting["task_id"] == generated["id"]
        assert call("ui_list_defects", linked)["items"] == [waiting]
        closed = call("ui_defect_action", {"defect_id": defect["id"], "expected_revision": pending_check["edit_revision"],
                                           "action": {"kind": "verify"}})
        assert closed["status"] == "closed" and closed["task_id"] == generated["id"]
        call("show_card", {"card": {"kind": "verify_defect", "id": defect["id"]}}, error=True)
        assert all(row["decision_key"] != verify["decision_key"] for row in show("queue")["items"])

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
        for kind, item, label in (("attachment", image, screenshot["name"]), ("defect", report, draft["title"])):
            assert call("ui_record_label", {"target": f"signoff://{kind}/{item['id']}"}) == {"label": label}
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
        new_draft = {"title": "Updated", "description": "**New**\n\n- [x] checked", "criteria": ["Updated check"]}
        updated = call("ui_edit_task", {**edit, "expected_revision": claimed["edit_revision"], "draft": new_draft})
        # A repeated submit or a stale draft must not overwrite the first edit.
        for description in (new_draft["description"], "**New**\n\n- [ ] checked"):
            call("ui_edit_task", {**edit, "expected_revision": claimed["edit_revision"],
                                  "draft": {**new_draft, "description": description}}, error=True)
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
        assert snapshot["verification_brief"] == {"title": "Updated", "description": "**New**\n\n- [x] checked"}
        assert snapshot["verification_criteria"] == ["Updated check"]
        rendered = call("ui_get_task", {"task_id": own["id"]})["latest_verification"]
        assert "<strong>New</strong>" in rendered["verification_description_html"]
        assert '<input disabled="" type="checkbox" checked=""' in rendered["verification_description_html"]
        edits = call("ui_edit_history", {"target": {"task": own["id"]}})["items"]
        assert len(edits) == 3 and edits[1]["id"] == change["id"]
        batch = {"tasks": [{"task_id": own["id"], "expected_revision": returned["edit_revision"]}],
                 "action": {"kind": "set_priority", "priority": "low" if returned["priority"] == "high" else "high"}}
        assert call("ui_batch_tasks", {"batch": batch})["changed"] == 1
        call("ui_batch_tasks", {"batch": batch}, error=True)
        assert set(call("ui_board_snapshot", {})["pending"]) == {"review", "defects", "inbox"}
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
        confirmed = {"title": "Corrected title", "description": "", "criteria": [], "card_request_id": card_id,
                     "placement": {"status": "planned", "priority": "normal"}}
        call("ui_create_task", {**confirmed, "placement": {"status": "ready", "priority": "normal"},
                                "criteria": ["Not a planning task"]}, error=True)
        created = call("ui_create_task", confirmed)
        assert call("ui_create_task", confirmed) == created
        assert call("ui_card_task", {"request_id": card_id})["task_id"] == created["id"]
        call("ui_create_task", {**confirmed, "title": "Conflicting retry"}, error=True)
        call("ui_create_task", {**confirmed, "card_request_id": "bad id"}, error=True)
        check_defect_retest(call, show)
        check_planning(call, tools)
        check_git_links(call, tools, directory)
        check_agent_status(call, show, database)
        check_progress_checklist(call)
        check_handoff_summary(call)
        check_task_changes(call)
        check_review_receipts(call)
        check_mcp_audit(call, tools, database)
        check_agent_transfer(call, database)
        check_inbox(call)
        check_task_batches(call, show, tools)
        # Hosts without a confirmation form cannot approve an execution plan.
        card = call("create_task", {"title": "No form", "request_id": str(uuid.uuid4())})
        call("prepare_task", {"target": {"task": card["id"]}, "expected_revision": card["edit_revision"],
                              "plan": "Verify", "add_criteria": ["Test"], "request_id": str(uuid.uuid4())},
             error=True)
        assert call("get_task", {"task_id": card["id"]})["task"] == card
        call("edit_task", {"task_id": card["id"], "expected_revision": card["edit_revision"],
                           "changes": {"description": "Different scope"}}, error=True)
        assert call("get_task", {"task_id": card["id"]})["task"] == card
        evidence_task = call("ui_create_task", {"title": "No consent", "description": "",
                             "criteria": ["Test"]})
        evidence_key = {"task_id": evidence_task["id"]}
        call("add_attachments", {"target": {"task": evidence_task["id"]},
             "expected_revision": evidence_task["edit_revision"], "files": [{"name": "test.log", "data": "YWJj"}]})
        attachment = call("get_task", evidence_key)["attachments"][0]
        holder = {**evidence_key, "claim_id": str(uuid.uuid4())}
        call("claim_task", {**holder, "agent": "Reader"})
        call("read_evidence", {**holder, "attachment_id": attachment["id"]}, error=True)
        # A host that cannot ask a human must never perform a destructive operation.
        call("create_project", {"name": "No confirmation support"}, error=True)
        target = call("ui_create_project", {"name": "No confirmation support"})
        call("delete_project", {"project_id": target["id"], "expected_updated_at": target["updated_at"]}, error=True)
        assert call("get_project", {"project_id": target["id"]})["project"]["name"] == target["name"]



def check_restore_generation(binary):
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder)
        with client(binary, path / "restore.sqlite3") as (_, call):
            project = call("ui_create_project", {"name": "Project before restore", "notes": ""})
            version = {"project_id": project["id"], "expected_updated_at": project["updated_at"]}
            task = call("ui_create_task", {"title": "Restore", "description": "", "criteria": ["Test"]})
            key = {"task_id": task["id"]}
            call("ui_add_task_comment", {**key, "body": "Shared ID", "request_id": str(uuid.uuid4())})
            backup = call("ui_backup", {"action": {"kind": "create"}})
            before = call("get_resume_context", key)
            preview = call("ui_backup", {"action": {"kind": "preview", "id": backup["id"]}})
            call("ui_backup", {"action": {"kind": "restore", "token": preview["token"]}})
            call("check_task_changes", {**key, "since": before["change_cursor"]}, error=True)
            call("get_resume_context", {**key, "since": before["resume_cursor"]}, error=True)
            call("ui_update_project", {**version, "name": "Stale draft", "notes": ""}, error=True)
            call("ui_delete_project", version, error=True)
            restored = call("list_projects", {})["items"][0]
            assert restored["name"] == project["name"] and restored["updated_at"] != project["updated_at"]
            fresh = call("get_resume_context", key)
            assert fresh["recent_comments"] == before["recent_comments"]
            assert call("check_task_changes", {**key, "since": fresh["change_cursor"]})["notices"] == []



if __name__ == "__main__":
    executable = sys.argv[1] if len(sys.argv) == 2 else "target/debug/signoff-mcp"
    with tempfile.TemporaryDirectory(prefix="signoff-mcp-") as directory:
        check_request_capabilities(executable, pathlib.Path(directory) / "request.sqlite3")
        smoke(executable, directory)
        smoke(executable, directory, live_ui=True)
    with tempfile.TemporaryDirectory(prefix="signoff-management-") as directory:
        smoke(executable, directory, management=True)
    check_restore_generation(executable)
    print("MCP smoke test passed.")
