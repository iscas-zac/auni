use aunic::{init_logger, GrpcServer, Orchestrator, WorkerManager, OrchestrationEvent, LspServer};
use std::thread;
use tokio::sync::{mpsc, broadcast};
use std::net::TcpListener;
use std::sync::Arc;
use std::path::PathBuf;

fn find_available_port(start: u16, end: u16) -> Option<u16> {
    for port in start..=end {
        if TcpListener::bind(format!("127.0.0.1:{}", port)).is_ok() {
            return Some(port);
        }
    }
    None
}

fn main() {
    init_logger(true, None);

    let port = find_available_port(50052, 50060).expect("No available port found");
    log::info!(target: "aunic::server", "Using port: {}", port);

    let config_path = PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic.toml");
    let worker_manager = if config_path.exists() {
        WorkerManager::from_config(port, &config_path).expect("Failed to load config")
    } else {
        WorkerManager::new(port)
    };

    let worker_manager = Arc::new(tokio::sync::Mutex::new(worker_manager));

    let (event_tx, event_rx) = mpsc::channel(32);
    let (outbound_tx, _outbound_rx) = broadcast::channel(64);
    let orchestrator = Orchestrator::new_shared(worker_manager.clone(), event_rx, outbound_tx);

    let grpc_server = GrpcServer::new(port, event_tx.clone());

    let event_tx_clone = event_tx.clone();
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
                log::error!(target: "aunic::grpc", "gRPC server error: {}", e);
            }
        });
    });

    let wm_clone = worker_manager.clone();
    LspServer::new()
        .on_hover(move |uri, _position, documents| {
            if let Some(text) = documents.get(uri) {
                let result = call_analyzer(&event_tx_clone, format!("hover_{}", uri), text.clone());
                Some(result)
            } else {
                None
            }
        })
        .on_action("listWorkers", move |_params, _ctx| {
            let wm = wm_clone.clone();
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let manager = wm.lock().await;
                let workers = manager.list_tools();
                Some(serde_json::json!({
                    "workers": workers
                }))
            })
        })
        .run();
}

fn call_analyzer(
    event_tx: &mpsc::Sender<OrchestrationEvent>,
    trace_id: String,
    text: String,
) -> String {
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
            .map(|r| r.text().unwrap_or("ok").to_string())
            .unwrap_or_default()
    })
}
