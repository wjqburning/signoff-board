use super::{ErrorData, Resource, Server, ToolRouter};
use rmcp::model::{ResourceTemplate, Tool};
use serde_json::json;

const INDEX: &str = "signoff://board/tools";

pub(super) fn index() -> Resource {
    Resource::new(INDEX, "signoff-tools")
        .with_description(
            concat!(
                "Read signoff://board/tools/{name} for one definition. ",
                "Start with get_task or resume with get_resume_context. ",
                "For changes only use check_task_changes. Before submission use get_task (compact=true, since=change_cursor)."
            ),
        )
        .with_mime_type("application/json")
}

pub(super) fn template() -> ResourceTemplate {
    ResourceTemplate::new(format!("{INDEX}/{{name}}"), "signoff-tool")
        .with_description(
            "One model-visible definition from tools/list. Use tools/call to invoke it.",
        )
        .with_mime_type("application/json")
}

pub(super) fn visible_to_model(tool: &Tool) -> bool {
    let Some(meta) = &tool.meta else { return true };
    if meta
        .get("openai/visibility")
        .is_some_and(|value| value == "private")
    {
        return false;
    }
    match meta.get("ui").and_then(|ui| ui.get("visibility")) {
        None => true,
        Some(value) => value
            .as_array()
            .is_some_and(|roles| roles.iter().any(|role| role == "model")),
    }
}

pub(super) fn model_tools(router: &ToolRouter<Server>) -> impl Iterator<Item = &Tool> {
    // get() excludes disabled routes without cloning the app-only schemas.
    router
        .map
        .keys()
        .filter_map(|name| router.get(name))
        .filter(|tool| visible_to_model(tool))
}

pub(super) fn plain_definition(tool: &Tool) -> Tool {
    let mut definition = tool.clone();
    // Codex discovers its sidebar through the plain catalog. Keep open_board's
    // icon there and omit only the duplicate used by inline cards.
    if tool.name == "show_card" {
        definition.icons = None;
    }
    definition
}

pub(super) fn read(
    router: &ToolRouter<Server>,
    uri: &str,
    apps: bool,
) -> Option<Result<String, ErrorData>> {
    let path = uri.strip_prefix(INDEX)?;
    let content = if path.is_empty() {
        let mut names: Vec<_> = model_tools(router).map(|tool| &tool.name).collect();
        names.sort_unstable();
        serde_json::to_string(&json!({ "uriTemplate": template().uri_template, "names": names }))
    } else {
        let name = path.strip_prefix('/')?;
        let Some(tool) = router.get(name).filter(|tool| visible_to_model(tool)) else {
            return Some(Err(ErrorData::resource_not_found(
                "Unknown resource.",
                None,
            )));
        };
        if apps {
            serde_json::to_string(tool)
        } else {
            serde_json::to_string(&plain_definition(tool))
        }
    };
    Some(content.map_err(|err| ErrorData::internal_error(err.to_string(), None)))
}
