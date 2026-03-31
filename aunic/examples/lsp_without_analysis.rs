use aunic::{init_logger, LspServer};

fn main() {
    let log_path = std::path::PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic/logs/lsp_without_analysis.log");
    init_logger(false, Some(log_path));

    log::info!(target: "aunic::lsp_simple", "Starting LSP server (without analysis)...");

    LspServer::new()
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
