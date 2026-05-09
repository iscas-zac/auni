use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, GlobalBlackboard, TaskResult, GraphQueryType, GraphQueryResult, NodeType, Relation};

use tokio::sync::{mpsc, oneshot, broadcast};
use tokio::time::{sleep, Duration};
use std::sync::Arc;
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    init_logger(true, None);

    println!("=== Graph Example: Building Call Graph with Tai-e ===");
    println!();
    println!("This example demonstrates:");
    println!("1. Compiling a sample Java project");
    println!("2. Analyzing the JAR with Tai-e");
    println!("3. Worker sends GraphFragment, blackboard merges into internal graph");
    println!("4. Querying the call graph from blackboard");
    println!();

    let example_dir = PathBuf::from("examples/graph_example");
    let jar_path = example_dir.join("graph-example.jar");

    if !jar_path.exists() {
        println!("JAR file not found. Building sample Java project...");
        let build_result = build_java_project(&example_dir);
        if !build_result {
            println!("Failed to build Java project. Exiting.");
            return;
        }
    }

    println!("JAR file: {:?}", jar_path);
    println!();

    let worker_manager = WorkerManager::from_config(50055, "examples/graph_example/taie.toml")
        .expect("Failed to load config");

    let (event_tx, event_rx) = mpsc::channel(32);
    let (outbound_tx, _outbound_rx) = broadcast::channel(64);
    let blackboard = Arc::new(GlobalBlackboard::new());
    let orchestrator = Orchestrator::new_with_blackboard(worker_manager, event_rx, blackboard.clone(), outbound_tx.clone());

    let grpc_server = GrpcServer::new(50055, event_tx.clone());

    tokio::spawn(async move {
        orchestrator.run().await;
    });

    tokio::spawn(async move {
        grpc_server.serve().await
    });

    println!("Waiting for Tai-e worker to connect...");
    sleep(Duration::from_millis(1000)).await;

    println!("\n=== Step 1: Analyzing JAR file ===");
    let mut params = std::collections::HashMap::new();
    params.insert("jar_path".to_string(), jar_path.to_string_lossy().to_string());
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "analyze-jar".to_string(),
        interaction_type: "analyzeJar".to_string(),
        parameters: params,
        reply_to: reply_tx,
    }).await.unwrap();

    match reply_rx.await {
        Ok(TaskResult::Success(msg)) => println!("Analysis completed: {}", msg),
        Ok(TaskResult::Error(msg)) => {
            println!("Analysis failed: {}", msg);
        }
        Err(_) => {
            println!("Failed to analyze JAR");
        }
    }

    println!("\n=== Step 2: Listing methods ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "list-methods".to_string(),
        interaction_type: "listMethods".to_string(),
        parameters: std::collections::HashMap::new(),
        reply_to: reply_tx,
    }).await.unwrap();

    match reply_rx.await {
        Ok(TaskResult::Success(msg)) => println!("Methods: {}", msg),
        Ok(TaskResult::Error(msg)) => println!("List methods failed: {}", msg),
        Err(_) => println!("Failed to list methods"),
    }

    println!("\n=== Step 3: Building call graph ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "build-call-graph".to_string(),
        interaction_type: "buildCallGraph".to_string(),
        parameters: std::collections::HashMap::new(),
        reply_to: reply_tx,
    }).await.unwrap();

    match reply_rx.await {
        Ok(TaskResult::Success(msg)) => println!("Call graph built: {}", msg),
        Ok(TaskResult::Error(msg)) => println!("Build call graph failed: {}", msg),
        Err(_) => println!("Failed to build call graph"),
    }

    println!("\n=== Step 4: Querying graph from blackboard ===");

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::Stats,
        reply_to: reply_tx,
    }).await.unwrap();

    if let Ok(GraphQueryResult::Stats { node_count, edge_count }) = reply_rx.await {
        println!("Graph statistics:");
        println!("  Nodes: {}", node_count);
        println!("  Edges: {}", edge_count);
    }

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::NodesByType { node_type: NodeType::new("method") },
        reply_to: reply_tx,
    }).await.unwrap();

    if let Ok(GraphQueryResult::Nodes { nodes }) = reply_rx.await {
        println!("\nMethod nodes ({}):", nodes.len());
        for node in &nodes {
            println!("  - {}", node.name);
        }
    }

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::EdgesByRelation { relation: "calls".to_string() },
        reply_to: reply_tx,
    }).await.unwrap();

    if let Ok(GraphQueryResult::Edges { edges }) = reply_rx.await {
        println!("\nCall edges ({}):", edges.len());
        for edge in &edges {
            if let (Some(from_node), Some(to_node)) = (
                blackboard.graph().get_node(edge.from),
                blackboard.graph().get_node(edge.to),
            ) {
                println!("  {} -> {}", from_node.name, to_node.name);
            }
        }
    }

    println!("\n=== Step 5: Querying callers/callees ===");

    let test_names = vec![
        "com.example.graph.Calculator",
        "com.example.graph.DataProcessor",
        "com.example.graph.Main",
    ];

    for prefix in test_names {
        let (reply_tx, reply_rx) = oneshot::channel();
        event_tx.send(OrchestrationEvent::GraphQuery {
            query_type: GraphQueryType::NodesByType { node_type: NodeType::new("method") },
            reply_to: reply_tx,
        }).await.unwrap();

        if let Ok(GraphQueryResult::Nodes { nodes }) = reply_rx.await {
            let matches: Vec<_> = nodes.iter()
                .filter(|n| n.name.contains(prefix))
                .collect();

            for node in matches {
                println!("\nMethod: {}", node.name);

                let callers: Vec<String> = blackboard.graph().predecessors(node.id)
                    .iter()
                    .filter_map(|id| blackboard.graph().get_node(*id).map(|n| n.name.clone()))
                    .collect();

                let callees: Vec<String> = blackboard.graph().successors(node.id)
                    .iter()
                    .filter_map(|id| blackboard.graph().get_node(*id).map(|n| n.name.clone()))
                    .collect();

                println!("  Callers ({}):", callers.len());
                for caller in &callers {
                    println!("    <- {}", caller);
                }

                println!("  Callees ({}):", callees.len());
                for callee in &callees {
                    println!("    -> {}", callee);
                }
            }
        }
    }

    println!("\n=== Done ===");

    let _ = event_tx.send(OrchestrationEvent::Shutdown).await;

    sleep(Duration::from_millis(200)).await;
}

fn build_java_project(example_dir: &PathBuf) -> bool {
    use std::process::Command;

    let build_script = example_dir.join("build.sh");
    if !build_script.exists() {
        println!("Build script not found: {:?}", build_script);
        return false;
    }

    let output = Command::new("bash")
        .arg(&build_script)
        .current_dir(example_dir)
        .output()
        .expect("Failed to execute build script");

    if output.status.success() {
        println!("Build successful");
        true
    } else {
        println!("Build failed: {}", String::from_utf8_lossy(&output.stderr));
        false
    }
}
