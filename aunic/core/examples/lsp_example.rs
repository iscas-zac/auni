use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, LspServer, OutboundEvent, TaskResult};
use std::thread;
use std::sync::Arc;
use tokio::sync::mpsc;

fn main() {
    let log_path = std::path::PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic/core/logs/lsp_example.log");
    init_logger(false, Some(log_path));

    log::info!(target: "aunic::lsp_example", "Starting LSP server...");

    let worker_manager = WorkerManager::from_config(50055, "/home/zhangchi/auni/auni_pixi/aunic/core/examples/lsptool/lsptool.toml")
        .expect("Failed to load config");

    let worker_manager = Arc::new(tokio::sync::Mutex::new(worker_manager));

    let (outbound_tx, outbound_rx) = tokio::sync::broadcast::channel::<OutboundEvent>(64);

    let (event_tx, event_rx) = mpsc::channel(32);
    let orchestrator = Orchestrator::new_shared(worker_manager.clone(), event_rx, outbound_tx);

    let grpc_server = GrpcServer::new(50055, event_tx.clone());

    let _orchestrator_thread = thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            orchestrator.run().await;
        });
    });

    let _grpc_thread = thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            if let Err(e) = grpc_server.serve().await {
                log::error!(target: "aunic::lsp_example", "gRPC server error: {}", e);
            }
        });
    });

    std::thread::sleep(std::time::Duration::from_millis(500));

    log::info!(target: "aunic::lsp_example", "gRPC threads started, entering stdio server...");

    let event_tx_clone = event_tx.clone();
    let wm_clone = worker_manager.clone();

    LspServer::new()
        .on_hover(move |uri, _position, documents| {
            log::info!(target: "aunic::lsp_example", "Hover request for: {}", uri);

            if let Some(text) = documents.get(uri) {
                let result = call_analyzer(&event_tx_clone, format!("hover_{}", uri), text.clone());
                log::info!(target: "aunic::lsp_example", "Analyzer result: {}", result);
                Some(result)
            } else {
                log::warn!(target: "aunic::lsp_example", "Document not found: {}", uri);
                None
            }
        })
        .on_action("analyze", |params, ctx| {
            if let Some(uri) = params.get("uri").and_then(|u| u.as_str()) {
                if let Some(text) = ctx.documents.get(uri) {
                    let char_count = text.len();
                    return Some(serde_json::json!({
                        "uri": uri,
                        "charCount": char_count
                    }));
                }
            }
            None
        })
        .on_action("listWorkers", move |_params, _ctx| {
            let wm = wm_clone.clone();
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let mut manager = wm.lock().await;
                let workers = manager.list_workers_with_status();
                log::info!(target: "aunic::lsp_example", "listWorkers returning {} workers", workers.len());
                Some(serde_json::json!({
                    "workers": workers
                }))
            })
        })
        .run_with_outbound_thread(outbound_rx, move || {
            Box::new(move |sender, event: serde_json::Value| {
                if let Ok(outbound_event) = serde_json::from_value::<OutboundEvent>(event.clone()) {
                    let notification = lsp_server::Notification::new(
                        "aunic/workerStatusChanged".to_string(),
                        event.clone()
                    );
                    let _ = sender.send(lsp_server::Message::Notification(notification));

                    match outbound_event {
                        OutboundEvent::WorkerConnected { worker_id } => {
                            log::info!(target: "aunic::lsp_example", "Worker connected: {}", worker_id);
                        }
                        OutboundEvent::WorkerDisconnected { worker_id } => {
                            log::info!(target: "aunic::lsp_example", "Worker disconnected: {}", worker_id);
                        }
                        OutboundEvent::WorkerReady { worker_id } => {
                            log::info!(target: "aunic::lsp_example", "Worker ready: {}", worker_id);
                        }
                        _ => {}
                    }
                }
            })
        });

    log::info!(target: "aunic::lsp_example", "Shutting down...");
}

fn call_analyzer(
    event_tx: &mpsc::Sender<OrchestrationEvent>,
    trace_id: String,
    text: String,
) -> String {
    log::debug!(target: "aunic::lsp_example", "Calling analyzer: trace_id={}", trace_id);

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let mut params = std::collections::HashMap::new();
        params.insert("text".to_string(), text);
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        let _ = event_tx.send(OrchestrationEvent::SubmitTask {
            worker_id: "document_analyzer".to_string(),
            trace_id,
            interaction_type: "count_chars".to_string(),
            parameters: params,
            reply_to: reply_tx,
        }).await;

        tokio::time::timeout(
            std::time::Duration::from_millis(500),
            reply_rx
        ).await.ok().and_then(|r| r.ok())
            .map(|r| match r {
                TaskResult::Success(msg) => msg,
                TaskResult::Error(msg) => msg,
            })
            .unwrap_or_default()
    })
}
