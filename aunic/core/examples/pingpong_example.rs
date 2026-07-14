use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, OutboundEvent, TaskResult};

use tokio::sync::{mpsc, oneshot, broadcast};
use tokio::time::{sleep, Duration, timeout};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    init_logger(true, None);

    println!("Testing Scheduler with pingpong tool...");

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let config_path = manifest_dir.join("examples").join("pingpong").join("pingpongtool.toml");
    let worker_manager = WorkerManager::from_config(50051, &config_path)
        .expect("Failed to load config");

    let (event_tx, event_rx) = mpsc::channel(32);
    let (outbound_tx, _outbound_rx) = broadcast::channel(64);
    let orchestrator = Orchestrator::new(worker_manager, event_rx, outbound_tx);

    let grpc_server = GrpcServer::new(50051, event_tx.clone());

    tokio::spawn(async move {
        orchestrator.run().await;
    });
    tokio::spawn(async move {
        grpc_server.serve().await
    });

    println!("Waiting for server to start...");
    sleep(Duration::from_millis(500)).await;

    let (reply_tx, reply_rx) = oneshot::channel();

    println!("Submitting ping task...");
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "pingpongtool".to_string(),
        trace_id: "test-trace-1".to_string(),
        interaction_type: "ping".to_string(),
        parameters: std::collections::HashMap::new(),
        reply_to: reply_tx,
    }).await.unwrap();

    println!("Waiting for response...");

    match timeout(Duration::from_secs(5), reply_rx).await {
        Ok(Ok(result)) => println!("Ping result: {}", result),
        Ok(Err(e)) => println!("Error receiving result: {:?}", e),
        Err(_) => println!("Timeout waiting for result"),
    }

    println!("Shutting down...");

    let _ = event_tx.send(OrchestrationEvent::Shutdown).await;

    sleep(Duration::from_millis(100)).await;

    println!("Done.");
}
