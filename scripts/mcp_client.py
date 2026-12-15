"""Isolated stdio MCP session for integration tests."""
from contextlib import contextmanager
import json
import os
import subprocess


@contextmanager
def client(binary, database, *, source=None, management=False):
    environment = {**os.environ, "SIGNOFF_BOARD_DB": str(database)}
    environment.pop("SIGNOFF_BOARD_UI_SOURCE", None)
    if source is not None:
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
                if params["name"] == "create_project":
                    assert form["message"].startswith("Create project") and params["arguments"]["name"].strip() in form["message"]
                else:
                    assert "#" in form["message"]
                assert form["requestedSchema"]["properties"]["confirm"]["type"] == "boolean"
                if callable(answer):
                    answer = answer(form["message"])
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
            yield request, call
        finally:
            server.stdin.close()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                raise
