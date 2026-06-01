use aunic::{init_logger, LspServer, ToolDescriptor, ToolType};

fn main() {
    let log_path = std::path::PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic/core/logs/lsp_without_analysis.log");
    init_logger(false, Some(log_path));

    log::info!(target: "aunic::lsp_simple", "Starting LSP server (without analysis)...");

    LspServer::new()
        .register_tool(ToolDescriptor::new("lsp_simple", env!("CARGO_PKG_VERSION"), ToolType::Inline))
        .on_hover(|uri, _position, _documents| {
            log::info!(target: "aunic::lsp_simple", "Hover request for: {}", uri);
            Some("42".to_string())
        })
        .on_action("ping", |_params, _ctx| {
            Some(serde_json::json!({
                "pong": true,
                "timestamp": chrono::Utc::now().to_rfc3339()
            }))
        })
        .on_action("listWorkers", |_params, _ctx| {
            Some(serde_json::json!({
                "workers": []
            }))
        })
        .run();

    log::info!(target: "aunic::lsp_simple", "Shutting down...");
}
