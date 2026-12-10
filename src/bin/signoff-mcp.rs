use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, ListResourcesResult, MetaObject, PaginatedRequestParams,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
        ResourceContents, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::stdio,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, json};
use signoff_board::{Decision, Error, Status, Store, Verification};

const BOARD_URI: &str = "ui://signoff-board/board.html";
const BOARD_MIME: &str = "text/html;profile=mcp-app";
const BOARD_HTML: &str = include_str!("../../assets/board.html");

#[derive(Clone)]
struct Server {
    store: Store,
    tool_router: ToolRouter<Self>,
}

#[derive(Deserialize, JsonSchema)]
struct List {
    status: Status,
    before_id: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct Detail {
    task_id: i64,
    before_event_id: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct Claim {
    task_id: i64,
    agent: String,
    /// Generate one UUID v4 for this claim and reuse it only when retrying.
    claim_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct Progress {
    task_id: i64,
    claim_id: String,
    /// Generate a new UUID v4 for each distinct update. Reuse it when retrying.
    request_id: String,
    note: String,
}

#[derive(Deserialize, JsonSchema)]
struct Verify {
    task_id: i64,
    claim_id: String,
    /// Generate a new UUID v4 for each distinct verification. Reuse it when retrying.
    request_id: String,
    verification: Verification,
}

#[derive(Deserialize, JsonSchema)]
struct Create {
    title: String,
    description: String,
    criteria: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Review {
    task_id: i64,
    verification_id: i64,
    decision: Decision,
    note: String,
}

fn widget_tool() -> MetaObject {
    MetaObject(Map::from_iter([
        ("ui".into(), json!({ "resourceUri": BOARD_URI })),
        (
            "openai/ui".into(),
            json!({ "entrypoints": [{"type": "global"}, {"type": "thread"}] }),
        ),
    ]))
}

fn ui_only() -> MetaObject {
    MetaObject(Map::from_iter([
        ("ui".into(), json!({ "visibility": ["app"] })),
        ("openai/visibility".into(), json!("private")),
        ("openai/widgetAccessible".into(), json!(true)),
    ]))
}

fn result<T: Serialize>(value: signoff_board::Result<T>) -> CallToolResult {
    let serialized = value.and_then(|value| serde_json::to_value(value).map_err(Error::from));
    match serialized {
        Ok(value) => CallToolResult::structured(value),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
    }
}

#[tool_router]
impl Server {
    fn new(store: Store) -> Self {
        Self {
            store,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "List Signoff Board tasks in one lane. Pass next_before_id as before_id to continue."
    )]
    async fn list_tasks(&self, Parameters(input): Parameters<List>) -> CallToolResult {
        result(self.store.list(input.status, input.before_id))
    }

    #[tool(
        description = "Read a task, its acceptance criteria, latest Agent verification, and paginated event history."
    )]
    async fn get_task(&self, Parameters(input): Parameters<Detail>) -> CallToolResult {
        result(self.store.detail(input.task_id, input.before_event_id))
    }

    #[tool(
        description = "Claim one Ready task atomically. Keep your claim_id for progress and verification. A returned task requires a new claim."
    )]
    async fn claim_task(&self, Parameters(input): Parameters<Claim>) -> CallToolResult {
        result(
            self.store
                .claim(input.task_id, &input.agent, &input.claim_id),
        )
    }

    #[tool(
        description = "Append a progress note to a task you own. Describe actual work or a blocker."
    )]
    async fn update_progress(&self, Parameters(input): Parameters<Progress>) -> CallToolResult {
        result(self.store.progress(
            input.task_id,
            &input.claim_id,
            &input.request_id,
            &input.note,
        ))
    }

    #[tool(
        description = "Record Agent verification against every acceptance criterion. Failed checks keep the task In Progress. All checks passing sends the task to Human Review. Report only observed results and evidence."
    )]
    async fn record_verification(&self, Parameters(input): Parameters<Verify>) -> CallToolResult {
        result(self.store.verify(
            input.task_id,
            &input.claim_id,
            &input.request_id,
            input.verification,
        ))
    }

    #[tool(title = "Signoff Board", description = "Open the interactive Signoff Board.", meta = widget_tool())]
    async fn open_board(&self) -> CallToolResult {
        CallToolResult::success(vec![ContentBlock::text("Signoff Board")])
    }

    #[tool(description = "Read the initial page of each board lane as one snapshot.", meta = ui_only())]
    async fn ui_board_snapshot(&self) -> CallToolResult {
        let snapshot = self.store.board().map(|lanes| json!({ "lanes": lanes }));
        result(snapshot)
    }

    #[tool(description = "Create a task from the board form.", meta = ui_only())]
    async fn ui_create_task(&self, Parameters(input): Parameters<Create>) -> CallToolResult {
        result(
            self.store
                .create(&input.title, &input.description, input.criteria),
        )
    }

    #[tool(description = "Record the user's explicit Approve or Return action on the displayed verification.", meta = ui_only())]
    async fn ui_review_task(&self, Parameters(input): Parameters<Review>) -> CallToolResult {
        result(self.store.review(
            input.task_id,
            input.verification_id,
            input.decision,
            &input.note,
        ))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_instructions(
                "Find work with list_tasks(status=ready), read the conditions with get_task, and claim it with claim_task. Generate a random UUID v4 for each new claim and request. Log progress while working. Verify every acceptance criterion and report actual evidence with record_verification. Only a human can provide sign-off through the board.",
            )
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resource = Resource::new(BOARD_URI, "signoff-board")
            .with_title("Signoff Board")
            .with_mime_type(BOARD_MIME);
        Ok(ListResourcesResult::with_all_items(vec![resource]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != BOARD_URI {
            return Err(ErrorData::resource_not_found("Unknown resource.", None));
        }
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![ResourceContents::text(BOARD_HTML, BOARD_URI).with_mime_type(BOARD_MIME)],
        )))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let service = Server::new(Store::local()?).serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
