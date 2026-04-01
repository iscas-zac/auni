use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, GlobalBlackboard, OutboundEvent};

use tokio::sync::{mpsc, oneshot, broadcast};
use tokio::time::{sleep, Duration};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    init_logger(true, None);
    
    println!("=== Yield Tool Example (with Yield/Resume) ===");
    println!("This example demonstrates task yielding and resuming:");
    println!("Step 1: tool_a computes A1 and YIELDS");
    println!("Step 2: Orchestrator detects yield, calls tool_b to process A1 -> B1");
    println!("Step 3: Orchestrator RESUMES tool_a with B1, tool_a computes A2");
    println!();
    
    let worker_manager = WorkerManager::from_config(50053, "examples/yieldtool/yieldtool.toml")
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

    // Submit task to tool_a - it will yield after computing A1
    println!("\n=== Submitting task to tool_a (will yield) ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "tool_a".to_string(),
        trace_id: "yield_workflow".to_string(),
        interaction: "compute".to_string(),
        params: vec!["initial".to_string()],
        reply_to: reply_tx,
    }).await.unwrap();

    // Spawn a task to monitor blackboard for yield events
    let event_tx_clone = event_tx.clone();
    let blackboard_clone = blackboard.clone();
    tokio::spawn(async move {
        loop {
            sleep(Duration::from_millis(100)).await;
            
            // Check if tool_a yielded
            if let Some(yield_info) = blackboard_clone.get("yield_workflow_yield") {
                println!("\n=== Detected yield: {} ===", yield_info);
                
                // Parse yield reason: "need_tool_b:process(A1)"
                let parts: Vec<&str> = yield_info.split(':').collect();
                if parts.len() == 2 && parts[0] == "need_tool_b" {
                    let process_cmd = parts[1];
                    let input = process_cmd.trim_start_matches("process(").trim_end_matches(')');
                    
                    // Step 2: Call tool_b
                    println!("\n=== Step 2: tool_b.process({}) ===", input);
                    let (reply_tx2, reply_rx2) = oneshot::channel();
                    event_tx_clone.send(OrchestrationEvent::SubmitTask {
                        worker_id: "tool_b".to_string(),
                        trace_id: "intermediate_step".to_string(),
                        interaction: "process".to_string(),
                        params: vec![input.to_string()],
                        reply_to: reply_tx2,
                    }).await.unwrap();
                    
                    let result2 = reply_rx2.await.expect("Step 2 failed");
                    println!("Step 2 result: {}", result2);
                    
                    // Step 3: Resume tool_a with result from tool_b
                    println!("\n=== Step 3: Resuming tool_a ===");
                    event_tx_clone.send(OrchestrationEvent::ResumeTask {
                        worker_id: "tool_a".to_string(),
                        trace_id: "yield_workflow".to_string(),
                        target_function: format!("compute:{}", result2),
                    }).await.unwrap();
                    
                    break;
                }
            }
        }
    });

    // Wait for final result from the original task
    match reply_rx.await {
        Ok(result) => {
            println!("\n=== Final Result ===");
            println!("Workflow completed with result: {}", result);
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
