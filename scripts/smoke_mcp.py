#!/usr/bin/env python3
"""Exercise the installed stdio entrypoint with a scratch database."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import uuid


def smoke(binary, directory):
    database = pathlib.Path(directory) / "board.sqlite3"
    with subprocess.Popen(
        [binary],
        env={**os.environ, "SIGNOFF_BOARD_DB": str(database)},
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    ) as server:
        next_id = 0

        def request(method, params=None, *, notification=False):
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
            assert response["id"] == next_id and "error" not in response, response
            return response["result"]

        def call(name, arguments, *, error=False):
            result = request("tools/call", {"name": name, "arguments": arguments})
            assert bool(result.get("isError")) == error, result
            return result.get("structuredContent")

        try:
            request("initialize", {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "signoff-smoke", "version": "0.1.0"},
            })
            request("notifications/initialized", {}, notification=True)
            tools = {tool["name"]: tool for tool in request("tools/list")["tools"]}
            board = tools["open_board"]["_meta"]
            assert board["ui"]["resourceUri"] == "ui://signoff-board/board.html"
            assert {"type": "global"} in board["openai/ui"]["entrypoints"]
            assert tools["ui_review_task"]["_meta"]["ui"]["visibility"] == ["app"]
            uri = request("resources/list")["resources"][0]["uri"]
            resource = request("resources/read", {"uri": uri})["contents"][0]
            assert resource["mimeType"] == "text/html;profile=mcp-app"
            assert "Signoff Board" in resource["text"] and "tools/call" in resource["text"]

            task = call("ui_create_task", {
                "title": "MCP smoke", "description": "Check transport and workflow.", "criteria": ["The check passes."],
            })
            task_id = task["id"]
            assert call("list_tasks", {"status": "ready"})["items"][0]["id"] == task_id
            assert call("ui_board_snapshot", {})["lanes"][0]["page"]["items"][0]["id"] == task_id
            claim_id = str(uuid.uuid4())
            claim = {"task_id": task_id, "claim_id": claim_id}
            call("claim_task", {**claim, "agent": "Codex"})
            call("claim_task", {**claim, "claim_id": str(uuid.uuid4()), "agent": "Other"}, error=True)
            call("update_progress", {**claim, "request_id": str(uuid.uuid4()), "note": "Ran acceptance checks."})
            passed = call("record_verification", {
                **claim, "request_id": str(uuid.uuid4()), "verification": {
                    "summary": "Acceptance check passed.",
                    "checks": [{"criterion": 1, "passed": True, "evidence": "Observed the expected output."}],
                    "references": [],
                },
            })
            assert passed["status"] == "in_review"
            call("ui_review_task", {
                "task_id": task_id, "verification_id": passed["latest_verification_id"],
                "decision": "approve", "note": "Reviewed.",
            })
            assert call("get_task", {"task_id": task_id})["task"]["status"] == "done"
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
    print("MCP smoke test passed.")
