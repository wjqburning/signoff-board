"""Run with FreeHand's src on PYTHONPATH. No model, credentials or installed MCP config."""
from collections import Counter
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from uuid import uuid4

from freehand import mcp, __version__
from mcp_client import client


def size(data):
    return len(json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode())


class Client(mcp.Client):
    def request(self, method, params=None):
        response = super().request(method, params)
        if method == "initialize":
            self.instructions = len(response["instructions"].encode())
        return response


def trial(binary, db, incremental, baseline=False):
    spec = {"command": binary, "env": {"SIGNOFF_BOARD_DB": str(db)}}
    stats = Counter()
    receipts = []
    # Only the separate board fixture performs human actions.
    with client(binary, db, apps=not baseline) as (_, board):
        task = board("ui_create_task", {"title": "Receipt", "description": "Verify the **saved** receipt.",
                    "criteria": ["Saved after restart"], "placement": {"status": "ready", "priority": "normal"}})
        key = {"task_id": task["id"]}
        with Client("board", spec) as session:
            tools = session.tools()
            visible = {tool["name"] for tool in tools
                       if "model" in tool.get("_meta", {}).get("ui", {}).get("visibility", ["model"])}
            if not baseline:
                index = session.request("resources/read", {"uri": "signoff://board/tools"})
                assert len(tools) == len(visible)
                assert visible == set(json.loads(index["contents"][0]["text"])["names"])
            assert "ui_review_task" not in visible
            print("FreeHand", __version__, "instructions", session.instructions, "tools", len(tools), "model", len(visible), "schema bytes", size(tools))

            def call(name, args):
                assert name in visible
                result = session.call(name, args)
                text = mcp.result_text(result)
                assert not result.get("isError") and text, text[:300]
                stats["calls"] += 1
                stats["request"] += size({"name": name, "arguments": args})
                stats["response"] += size(result)
                stats["text"] += len(text.encode())
                return result["structuredContent"]

            # Check the no-form boundary separately from the measured workflow.
            draft = board("ui_create_task", {"title": "Draft", "description": "", "criteria": [], "placement": {"status": "planned", "priority": "normal"}})
            declined = session.call("prepare_task", {"target": {"task": draft["id"]},
                "expected_revision": draft["edit_revision"], "plan": "Verify", "add_criteria": ["Check"],
                "request_id": str(uuid4())})
            assert declined["isError"] and board("get_task", {"task_id": draft["id"]})["task"] == draft
            for number in [1, 2]:
                detail = call("get_task", key)
                assert detail["task"]["status"] == "ready"
                claim = {**key, "claim_id": str(uuid4())}
                call("claim_task", {**claim, "agent": "FreeHand"})
                full = call("get_resume_context", claim)
                assert full["next_step"] == "continue_claim"
                resume = {**claim, "since": full["resume_cursor"]} if incremental else claim
                unchanged = call("get_resume_context", resume)
                if incremental:
                    assert unchanged["changes"] == {}
                if number == 1:
                    board("ui_edit_task", {**key, "expected_revision": detail["task"]["edit_revision"],
                          "draft": {"title": "Receipt", "criteria": ["Saved after restart"],
                                    "description": "Confirm the **saved** receipt survives two restarts."},
                          "context": detail["task"]["context"]})
                note = f"## Test {number}\n- [x] Reopened receipt"
                call("update_progress", {**claim, "note": note, "request_id": str(uuid4()), **({"compact": True} if incremental else {})})
                changed = call("get_resume_context", resume)
                assert (changed["changes"] if incremental else changed)["latest_progress"]["note"] == note
                confirmation = {}
                if number == 1:
                    data = changed["changes"] if incremental else changed
                    assert "two restarts" in data["task"]["description"]
                    confirmation["requirements_change_id"] = data["requirements_change"]["id"]
                    # An MCP process restart invalidates its in-memory cursor, never the claim.
                    with mcp.Client("board", spec) as other:
                        expired = other.call("get_resume_context", {**claim, "since": changed["resume_cursor"]})
                        assert expired["isError"] and "cursor" in mcp.result_text(expired).lower()
                        recovered = other.call("get_resume_context", claim)["structuredContent"]
                        assert recovered["next_step"] == "continue_claim" and recovered["latest_progress"]["note"] == note
                evidence = f"Receipt persisted · run {number}"
                verification = {"summary": f"Verified round {number}", "checks": [
                    {"criterion": 1, "passed": True, "evidence": evidence}]}
                if number == 2:
                    verification["responses"] = [{"return_id": detail["latest_return"]["id"], "item": 1,
                        "addressed": True, "note": "Repeated after restart", "criterion": 1}]
                passed = call("record_verification", {**claim, **confirmation, "request_id": str(uuid4()), "verification": verification})
                assert passed["status"] == "in_review"
                card = session.call("show_card", {"card": {"kind": "review", "id": task["id"]}})
                assert verification["summary"] in mcp.result_text(card)
                review = board("get_task", key)["latest_verification"]
                assert review["verification"]["checks"][0]["evidence"] == evidence
                receipts.append((review["verification"]["summary"], evidence))
                board("ui_review_task", {**key, "verification_id": passed["latest_verification_id"],
                      "decision": "return" if number == 1 else "approve",
                      "note": "Repeat after restart" if number == 1 else "Checked"})
            final = call("get_task", key)
            assert final["task"]["status"] == "done"
            assert final["latest_verification"]["verification"]["responses"][0]["addressed"]
            print("incremental" if incremental else "full", dict(stats))
            return receipts, stats


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        binary = str(Path(sys.argv[1]).resolve(strict=True))
        if len(sys.argv) > 2:
            old, _ = trial(str(Path(sys.argv[2]).resolve(strict=True)), Path(directory) / "old.db", False, True)
        full, before = trial(binary, Path(directory) / "full.db", False)
        if len(sys.argv) > 2:
            assert old == full
        delta, after = trial(binary, Path(directory) / "delta.db", True)
        assert full == delta and after["response"] < before["response"] and after["text"] < before["text"]
