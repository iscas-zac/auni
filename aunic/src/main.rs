use aunic::{init_logger, GrpcServer, Orchestrator, WorkerManager};
use std::thread;
use tokio::sync::mpsc;

mod lsp_server;

fn main() {
    init_logger(true, None);
    
    let worker_manager = WorkerManager::new(50052);
    
    let (event_tx, event_rx) = mpsc::channel(32);
    let orchestrator = Orchestrator::new(worker_manager, event_rx);
    
    let grpc_server = GrpcServer::new(50052, event_tx);
    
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
    
    log::info!(target: "aunic::server", "Aunic Server started on 127.0.0.1:50052");
    
    lsp_server::run_stdio_server();
    
    log::info!(target: "aunic::server", "Shutting down");
}
