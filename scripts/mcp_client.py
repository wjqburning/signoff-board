"""Isolated stdio MCP session for integration tests."""
from contextlib import contextmanager
import base64
import hmac
import json
import os
import subprocess
import time
import uuid


def timeline(detail):
    items = detail["events"]["items"]
    if "event_order" not in detail:
        return items
    shared = [detail.get(key) for key in ("latest_verification", "latest_return", "latest_release")]
    shared.extend((detail.get("earlier_verifications") or {}).get("items", []))
    events = {event["id"]: event for event in shared if event}
    for event in items:
        assert event["id"] not in events
        events[event["id"]] = event
    order = detail["event_order"]
    assert order == sorted(set(order), reverse=True)
    assert all(event["id"] in order for event in items)
    return [events[key] for key in order]


def signed_call(session, name, arguments, *, issued_at=None):
    issued_at = int(time.time()) if issued_at is None else issued_at
    nonce = str(uuid.uuid4())
    payload = json.dumps(arguments, ensure_ascii=False)
    message = f"{name}\n{issued_at}\n{nonce}\n{payload}".encode()
    signature = base64.b64encode(hmac.digest(session.encode(), message, "sha256")).decode()
    return {"name": name, "arguments": {
        "issued_at": issued_at, "nonce": nonce, "payload": payload, "signature": signature,
    }}


@contextmanager
def client(binary, database, *, source=None, management=False, apps=True, stateless=False):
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
        client_info = {"name": "signoff-smoke", "version": "0.1.0"}
        capabilities = {"elicitation": {"form": {}}} if management else {}
        if apps:
            capabilities["extensions"] = {"io.modelcontextprotocol/ui": {}}

        def request(method, params=None, *, notification=False, answer=None, error_code=None):
            nonlocal next_id
            message = {"jsonrpc": "2.0", "method": method}
            if stateless:
                params = dict(params or {})
                params["_meta"] = {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientInfo": client_info,
                    "io.modelcontextprotocol/clientCapabilities": capabilities,
                    **params.get("_meta", {}),
                }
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
            assert response["id"] == next_id, response
            if error_code is not None:
                assert response.get("error", {}).get("code") == error_code, response
                return response["error"]
            assert "error" not in response, response
            return response["result"]

        session_key = "signoff-board/ui-session"
        ui_session = None

        def call(name, arguments, *, error=False, answer=None):
            nonlocal ui_session
            params = {"name": name, "arguments": arguments}
            if apps and name.startswith("ui_") and name != "ui_board_source":
                if ui_session is None:
                    call("ui_board_source", {})
                params = signed_call(ui_session, name, arguments)
            result = request("tools/call", params, answer=answer)
            if name == "ui_board_source" and not error:
                ui_session = result["_meta"][session_key]
                assert ui_session and ui_session not in json.dumps([result["content"], result["structuredContent"]])
            assert bool(result.get("isError")) == error, result
            return result.get("structuredContent")

        try:
            if stateless:
                request("server/discover")
            else:
                request("initialize", {
                    "protocolVersion": "2025-11-25",
                    "capabilities": capabilities,
                    "clientInfo": client_info,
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
