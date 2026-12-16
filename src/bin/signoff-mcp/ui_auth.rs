//! App-only calls travel through hosts that can discard request metadata.
//! Only the initial app result contains the key. Sign the exact JSON string so
//! host reserialization cannot affect field order or Unicode escaping.
use super::{Server, discovery};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use rmcp::model::{CallToolRequestParams, JsonObject, MetaObject, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const WINDOW_SECS: u64 = 60;
const MAX_RECENT_CALLS: usize = 16_384;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SignedCall {
    issued_at: u64,
    nonce: String,
    payload: String,
    signature: String,
}

pub(super) struct AppSession {
    key: String,
    replay: Mutex<ReplayWindow>,
}

impl AppSession {
    pub(super) fn new() -> Self {
        Self {
            key: Uuid::new_v4().to_string(),
            replay: Mutex::default(),
        }
    }

    pub(super) fn source_meta(&self) -> MetaObject {
        MetaObject(JsonObject::from_iter([(
            "signoff-board/ui-session".into(),
            json!(self.key),
        )]))
    }

    pub(super) fn verify(&self, request: &mut CallToolRequestParams) -> Option<()> {
        let call: SignedCall =
            serde_json::from_value(Value::Object(request.arguments.take()?)).ok()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        if now.abs_diff(call.issued_at) > WINDOW_SECS {
            return None;
        }
        let nonce = Uuid::parse_str(&call.nonce).ok()?;
        let signature = STANDARD.decode(call.signature).ok()?;
        let mut mac = Hmac::<Sha256>::new_from_slice(self.key.as_bytes()).ok()?;
        mac.update(format!("{}\n{}\n{}\n", request.name, call.issued_at, call.nonce).as_bytes());
        mac.update(call.payload.as_bytes());
        mac.verify_slice(&signature).ok()?;

        self.replay
            .lock()
            .ok()?
            .reserve(now, call.issued_at, nonce)?;
        request.arguments = Some(serde_json::from_str(&call.payload).ok()?);
        Some(())
    }
}

// Reserve before dispatch. A clock correction must not revive expired proofs.
#[derive(Default)]
struct ReplayWindow {
    oldest: u64,
    seen: BTreeSet<(u64, Uuid)>,
}

impl ReplayWindow {
    fn reserve(&mut self, now: u64, issued_at: u64, nonce: Uuid) -> Option<()> {
        self.oldest = self.oldest.max(now.saturating_sub(WINDOW_SECS));
        while self.seen.first().is_some_and(|(ts, _)| *ts < self.oldest) {
            self.seen.pop_first();
        }
        if issued_at < self.oldest || self.seen.len() >= MAX_RECENT_CALLS {
            return None;
        }
        self.seen.insert((issued_at, nonce)).then_some(())
    }
}

pub(super) const SOURCE: &str = "ui_board_source";

impl Server {
    pub(super) fn app_tools(&self) -> Vec<Tool> {
        let mut tools = self.tool_router.list_all();
        for tool in &mut tools {
            if tool.name == SOURCE || discovery::visible_to_model(tool) {
                continue;
            }
            let mut input = tool.input_schema.as_ref().clone();
            let mut schema = rmcp::handler::server::tool::schema_for_input::<SignedCall>()
                .expect("signed call schema");
            let schema_root = Arc::make_mut(&mut schema);
            if let Some(defs) = input.remove("$defs") {
                schema_root.insert("$defs".into(), defs);
            }
            let payload = &mut schema_root["properties"]["payload"];
            payload["contentMediaType"] = json!("application/json");
            payload["contentSchema"] = Value::Object(input);
            tool.input_schema = schema;
        }
        tools
    }
}
