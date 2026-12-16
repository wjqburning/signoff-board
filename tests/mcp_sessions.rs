#![cfg(all(feature = "mcp", feature = "desktop"))]

use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use signoff_board::Store;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

struct Client {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn start(database: &Path, name: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_signoff-mcp"))
            .env("SIGNOFF_BOARD_DB", database)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self { child, output };
        let info = client.request(
            "initialize",
            json!({
                "protocolVersion":"2025-11-25",
                "capabilities":{"extensions":{"io.modelcontextprotocol/ui":{}}},
                "clientInfo":{"name":name,"version":"4.5.6"}
            }),
        );
        assert_eq!(info["serverInfo"]["name"], "signoff-mcp");
        assert_eq!(info["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        writeln!(
            client.child.stdin.as_mut().unwrap(),
            "{}",
            json!({
                "jsonrpc":"2.0","method":"notifications/initialized"
            })
        )
        .unwrap();
        client
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({
                "jsonrpc":"2.0","id":1,"method":method,"params":params,
            })
        )
        .unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let mut message: Value = serde_json::from_str(&line).unwrap();
        assert!(
            message.get("error").is_none() && message["result"]["isError"] != true,
            "{message}"
        );
        message["result"].take()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        self.child.wait().unwrap();
    }
}

fn connections(store: &Store, count: usize) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut state = serde_json::to_value(store.mcp_diagnostics().unwrap()).unwrap();
        assert_eq!(state["desktop_version"], env!("CARGO_PKG_VERSION"));
        let items = state["connections"].take();
        if items.as_array().unwrap().len() == count {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "expected {count} connections, saw {items}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn stdio_connections_are_live_board_specific_and_ignore_revision_polls() {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("test.sqlite3");
    let store = Store::open(&db).unwrap();
    let other = Store::open(directory.path().join("other.sqlite3")).unwrap();
    connections(&store, 0);
    let sessions = directory.path().join("test.sqlite3.mcp-sessions");
    std::fs::create_dir(&sessions).unwrap();
    let unrelated = sessions.join("3037e851-5a82-47c7-9132-52adde79ef56.json");
    std::fs::write(&unrelated, "unrelated").unwrap();
    let mut first = Client::start(&db, "Client A");
    let app = first.request(
        "tools/call",
        json!({"name":"ui_board_source","arguments":{}}),
    );
    let initial = connections(&store, 1);
    let client = &initial[0]["client"];
    assert_eq!(client["name"], "Client A");
    assert_eq!(client["version"], "4.5.6");
    assert_eq!(client["server_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(client["pid"], first.child.id());
    let session = app["_meta"]["signoff-board/ui-session"].as_str().unwrap();
    let poll = || {
        let name = "ui_board_revision";
        let issued_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let nonce = Uuid::new_v4();
        let payload = "{}";
        let mut mac = Hmac::<Sha256>::new_from_slice(session.as_bytes()).unwrap();
        mac.update(format!("{name}\n{issued_at}\n{nonce}\n{payload}").as_bytes());
        json!({"name": name, "arguments": {
            "issued_at": issued_at, "nonce": nonce, "payload": payload,
            "signature": STANDARD.encode(mac.finalize().into_bytes())
        }})
    };
    let revision = first.request("tools/call", poll());
    assert_eq!(connections(&store, 1), initial);
    thread::sleep(Duration::from_millis(30));
    first.request("tools/call", json!({"name":"list_projects","arguments":{}}));
    assert!(
        connections(&store, 1)[0]["active_ms"].as_u64().unwrap()
            > initial[0]["active_ms"].as_u64().unwrap()
    );
    assert_eq!(first.request("tools/call", poll()), revision);
    let second = Client::start(&db, "Client B");
    connections(&store, 2);
    connections(&other, 0);
    first.child.kill().unwrap();
    drop(first);
    assert_eq!(connections(&store, 1)[0]["client"]["name"], "Client B");
    drop(second);
    connections(&store, 0);
    assert_eq!(std::fs::read_dir(sessions).unwrap().count(), 1);
    assert_eq!(std::fs::read_to_string(unrelated).unwrap(), "unrelated");
}

#[test]
fn restart_recovers_progress_without_reissuing_or_disclosing_the_claim() {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("restart.sqlite3");
    let store = Store::open(&db).unwrap();
    let task = store
        .create("Resume", "Current brief", vec!["Check".into()])
        .unwrap();
    let claim = uuid::Uuid::new_v4().to_string();
    let mut original = Client::start(&db, "Client A");
    original.request(
        "tools/call",
        json!({
            "name":"claim_task", "arguments":{"task_id":task.id,"agent":"Agent A","claim_id":claim}
        }),
    );
    original.request(
        "tools/call",
        json!({
            "name":"update_progress", "arguments":{
                "task_id":task.id, "claim_id":claim, "request_id":uuid::Uuid::new_v4().to_string(),
                "note":"**Completed** step one", "state":"running"
            }
        }),
    );
    drop(original);
    let before = store.detail(task.id, None).unwrap();
    let mut restarted = Client::start(&db, "Client A");
    let mut request = json!({"name":"get_resume_context","arguments":{"task_id":task.id}});
    let preview = restarted.request("tools/call", request.clone());
    assert_eq!(
        preview["structuredContent"]["next_step"],
        "request_transfer_or_use_original_claim"
    );
    assert!(!preview.to_string().contains(&claim));
    request["arguments"]["claim_id"] = json!(claim);
    let resumed = restarted.request("tools/call", request);
    assert!(!resumed.to_string().contains(&claim));
    let context = &resumed["structuredContent"];
    assert_eq!(context["next_step"], "continue_claim");
    assert_eq!(context["latest_progress"]["note"], "**Completed** step one");
    assert_eq!(
        context["active_claim_event_id"],
        before.active_claim_event_id.unwrap()
    );
    assert_eq!(
        store.detail(task.id, None).unwrap().events.items.len(),
        before.events.items.len()
    );
}
