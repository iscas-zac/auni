use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, GlobalBlackboard, TaskResult};

use tokio::sync::{mpsc, oneshot, broadcast};
use tokio::time::{sleep, Duration};
use std::sync::Arc;
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    init_logger(true, None);

    println!("=== Yield Tool Example (with Yield/Resume) ===");
    println!("This example demonstrates task yielding and resuming:");
    println!("Step 1: tool_a computes A1 and YIELDS");
    println!("Step 2: Orchestrator detects yield, calls tool_b to process A1 -> B1");
    println!("Step 3: Orchestrator RESUMES tool_a with B1, tool_a computes A2");
    println!();

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let config_path = manifest_dir.join("examples").join("yieldtool").join("yieldtool.toml");
    let worker_manager = WorkerManager::from_config(50053, &config_path)
        .expect("Failed to load config");

    let (event_tx, event_rx) = mpsc::channel(32);
    let (outbound_tx, _outbound_rx) = broadcast::channel(64);
    let blackboard = Arc::new(GlobalBlackboard::new());
    let orchestrator = Orchestrator::new_with_blackboard(worker_manager, event_rx, blackboard.clone(), outbound_tx);

    let grpc_server = GrpcServer::new(50053, event_tx.clone());

    tokio::spawn(async move {
        orchestrator.run().await;
    });
    tokio::spawn(async move {
        grpc_server.serve().await
    });

    println!("Waiting for server to start...");
    sleep(Duration::from_millis(500)).await;

    println!("\n=== Submitting task to tool_a (will yield) ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "tool_a".to_string(),
        trace_id: "yield_workflow".to_string(),
        interaction_type: "compute".to_string(),
        parameters: {
            let mut p = std::collections::HashMap::new();
            p.insert("input".to_string(), "initial".to_string());
            p
        },
        reply_to: reply_tx,
    }).await.unwrap();

    let event_tx_clone = event_tx.clone();
    let blackboard_clone = blackboard.clone();
    tokio::spawn(async move {
        loop {
            sleep(Duration::from_millis(100)).await;

            if let Some(yield_info) = blackboard_clone.get("yield_workflow_yield") {
                println!("\n=== Detected yield: {} ===", yield_info);

                let parts: Vec<&str> = yield_info.split(':').collect();
                if parts.len() == 2 && parts[0] == "need_tool_b" {
                    let process_cmd = parts[1];
                    let input = process_cmd.trim_start_matches("process(").trim_end_matches(')');

                    println!("\n=== Step 2: tool_b.process({}) ===", input);
                    let (reply_tx2, reply_rx2) = oneshot::channel();
                    event_tx_clone.send(OrchestrationEvent::SubmitTask {
                        worker_id: "tool_b".to_string(),
                        trace_id: "intermediate_step".to_string(),
                        interaction_type: "process".to_string(),
                        parameters: {
                            let mut p = std::collections::HashMap::new();
                            p.insert("input".to_string(), input.to_string());
                            p
                        },
                        reply_to: reply_tx2,
                    }).await.unwrap();

                    let result2 = reply_rx2.await.expect("Step 2 failed");
                    let result2_text = match result2 {
                        TaskResult::Success(msg) => msg,
                        TaskResult::Error(msg) => {
                            println!("Step 2 error: {}", msg);
                            return;
                        }
                    };
                    println!("Step 2 result: {}", result2_text);

                    println!("\n=== Step 3: Resuming tool_a ===");
                    event_tx_clone.send(OrchestrationEvent::ResumeTask {
                        worker_id: "tool_a".to_string(),
                        trace_id: "yield_workflow".to_string(),
                        target_function: format!("compute:{}", result2_text),
                    }).await.unwrap();

                    break;
                }
            }
        }
    });

    match reply_rx.await {
        Ok(result) => {
            println!("\n=== Final Result ===");
            match result {
                TaskResult::Success(msg) => println!("Workflow completed with result: {}", msg),
                TaskResult::Error(msg) => println!("Workflow failed: {}", msg),
            }
        }
        Err(_) => {
            println!("Task did not complete normally");
        }
    }

    sleep(Duration::from_millis(100)).await;

    let _ = event_tx.send(OrchestrationEvent::Shutdown).await;

    sleep(Duration::from_millis(200)).await;
    println!("\nDone.");
}
