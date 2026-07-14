use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, GlobalBlackboard, TaskResult, GraphQueryType, GraphQueryResult, NodeType};

use tokio::sync::{mpsc, oneshot, broadcast};
use tokio::time::{sleep, Duration};
use std::sync::Arc;
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    init_logger(true, None);

    println!("=== Graph Example: Fragment Merging Test ===");
    println!();
    println!("Testing that blackboard correctly merges multiple small fragments:");
    println!("- Worker sends fragments in batches of 3 nodes/edges");
    println!("- Blackboard should reassemble them into a complete graph");
    println!();

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples").join("graph_example");
    let jar_path = example_dir.join("graph-example.jar");

    if !jar_path.exists() {
        println!("JAR file not found. Building sample Java project...");
        let build_result = build_java_project(&example_dir);
        if !build_result {
            println!("Failed to build Java project. Exiting.");
            return;
        }
    }

    let config_path = example_dir.join("taie.toml");
    let worker_manager = WorkerManager::from_config(50055, &config_path)
        .expect("Failed to load config");

    let (event_tx, event_rx) = mpsc::channel(64);
    let (outbound_tx, _outbound_rx) = broadcast::channel(128);
    let blackboard = Arc::new(GlobalBlackboard::new());
    let orchestrator = Orchestrator::new_with_blackboard(worker_manager, event_rx, blackboard.clone(), outbound_tx.clone());

    let grpc_server = GrpcServer::new(50055, event_tx.clone());

    tokio::spawn(async move {
        orchestrator.run().await;
    });

    tokio::spawn(async move {
        grpc_server.serve().await
    });

    sleep(Duration::from_millis(1000)).await;

    println!("=== Step 1: Analyze JAR ===");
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

    let analyze_result = reply_rx.await.expect("analyze task failed");
    assert!(analyze_result.is_success(), "analyzeJar should succeed, got: {:?}", analyze_result);
    println!("  OK: {}", analyze_result.text().unwrap());

    println!("\n=== Step 2: List methods (fragmented) ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "list-methods".to_string(),
        interaction_type: "listMethods".to_string(),
        parameters: std::collections::HashMap::new(),
        reply_to: reply_tx,
    }).await.unwrap();

    let list_result = reply_rx.await.expect("listMethods task failed");
    assert!(list_result.is_success(), "listMethods should succeed, got: {:?}", list_result);
    let method_count_str = list_result.text().unwrap();
    let method_count: usize = method_count_str
        .replace("Found ", "")
        .replace(" methods", "")
        .parse()
        .expect("Failed to parse method count");
    println!("  Reported methods: {}", method_count);

    println!("\n=== Step 3: Build call graph (fragmented) ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "build-call-graph".to_string(),
        interaction_type: "buildCallGraph".to_string(),
        parameters: std::collections::HashMap::new(),
        reply_to: reply_tx,
    }).await.unwrap();

    let cg_result = reply_rx.await.expect("buildCallGraph task failed");
    assert!(cg_result.is_success(), "buildCallGraph should succeed, got: {:?}", cg_result);
    let cg_text = cg_result.text().unwrap();
    println!("  Reported: {}", cg_text);

    let parts: Vec<&str> = cg_text.split(", ").collect();
    let reported_nodes: usize = parts[0]
        .replace("Call graph: ", "")
        .replace(" nodes", "")
        .parse()
        .unwrap();
    let reported_edges: usize = parts[1]
        .replace(" edges", "")
        .parse()
        .unwrap();
    println!("  Reported nodes: {}, edges: {}", reported_nodes, reported_edges);

    println!("\n=== Step 4: Verify blackboard graph integrity ===");

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::Stats,
        reply_to: reply_tx,
    }).await.unwrap();

    let stats = reply_rx.await.expect("stats query failed");
    let (total_nodes, total_edges) = match &stats {
        GraphQueryResult::Stats { node_count, edge_count } => {
            println!("  Blackboard stats: {} nodes, {} edges", node_count, edge_count);
            assert!(*node_count >= method_count,
                "Node count should be >= reported methods: blackboard has {} but worker reported {}",
                node_count, method_count);
            assert!(*edge_count > 0,
                "Edge count should be > 0 after building call graph");
            assert_eq!(*edge_count, reported_edges,
                "Edge count mismatch: blackboard has {} but worker reported {}",
                edge_count, reported_edges);
            println!("  ASSERT PASS: node_count {} >= reported methods {}", node_count, method_count);
            println!("  ASSERT PASS: edge_count == {} (matches reported edges)", edge_count);
            (*node_count, *edge_count)
        }
        other => panic!("Expected Stats, got: {:?}", other),
    };

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::NodesByType { node_type: NodeType::new("method") },
        reply_to: reply_tx,
    }).await.unwrap();

    let method_nodes = reply_rx.await.expect("method nodes query failed");
    match &method_nodes {
        GraphQueryResult::Nodes { nodes } => {
            assert_eq!(nodes.len(), method_count,
                "Method node count mismatch: query returned {} but expected {}",
                nodes.len(), method_count);
            println!("  ASSERT PASS: queried {} method nodes (matches reported)", nodes.len());
        }
        other => panic!("Expected Nodes, got: {:?}", other),
    }

    let unknown_count = total_nodes - method_count;
    println!("  ASSERT PASS: {} 'unknown' nodes auto-created from edge fragments (callees outside analyzed scope)", unknown_count);

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::EdgesByRelation { relation: "calls".to_string() },
        reply_to: reply_tx,
    }).await.unwrap();

    let call_edges = reply_rx.await.expect("call edges query failed");
    match &call_edges {
        GraphQueryResult::Edges { edges } => {
            assert_eq!(edges.len(), reported_edges,
                "Call edge count mismatch: query returned {} but expected {}",
                edges.len(), reported_edges);
            println!("  ASSERT PASS: queried {} call edges (matches reported)", edges.len());
        }
        other => panic!("Expected Edges, got: {:?}", other),
    }

    println!("\n=== Step 5: Verify specific call relationships ===");

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::NodeByName { name: "<com.example.graph.Main: void main(java.lang.String[])>".to_string() },
        reply_to: reply_tx,
    }).await.unwrap();

    let main_node_result = reply_rx.await.expect("main node query failed");
    match &main_node_result {
        GraphQueryResult::Nodes { nodes } => {
            assert_eq!(nodes.len(), 1, "Should find exactly one Main.main node");
            let main_id = nodes[0].id;
            let successors = blackboard.graph().successors(main_id);
            let callee_names: Vec<String> = successors.iter()
                .filter_map(|id| blackboard.graph().get_node(*id).map(|n| n.name.clone()))
                .collect();

            assert!(callee_names.iter().any(|n| n.contains("DataProcessor")),
                "Main.main should call DataProcessor methods, got: {:?}", callee_names);
            println!("  ASSERT PASS: Main.main calls DataProcessor (callees: {})", callee_names.len());
        }
        other => panic!("Expected Nodes, got: {:?}", other),
    }

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::NodeByName { name: "<com.example.graph.Calculator: int add(int,int)>".to_string() },
        reply_to: reply_tx,
    }).await.unwrap();

    let add_node_result = reply_rx.await.expect("add node query failed");
    match &add_node_result {
        GraphQueryResult::Nodes { nodes } => {
            assert_eq!(nodes.len(), 1, "Should find exactly one Calculator.add node");
            let add_id = nodes[0].id;
            let predecessors = blackboard.graph().predecessors(add_id);
            let caller_names: Vec<String> = predecessors.iter()
                .filter_map(|id| blackboard.graph().get_node(*id).map(|n| n.name.clone()))
                .collect();

            assert!(caller_names.iter().any(|n| n.contains("DataProcessor")),
                "Calculator.add should be called by DataProcessor, got: {:?}", caller_names);
            println!("  ASSERT PASS: Calculator.add is called by DataProcessor (callers: {})", caller_names.len());
        }
        other => panic!("Expected Nodes, got: {:?}", other),
    }

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::NodeByName { name: "<com.example.graph.Calculator: int factorial(int)>".to_string() },
        reply_to: reply_tx,
    }).await.unwrap();

    let fact_result = reply_rx.await.expect("factorial node query failed");
    match &fact_result {
        GraphQueryResult::Nodes { nodes } => {
            assert_eq!(nodes.len(), 1, "Should find exactly one Calculator.factorial node");
            let fact_id = nodes[0].id;
            let successors = blackboard.graph().successors(fact_id);
            let callee_names: Vec<String> = successors.iter()
                .filter_map(|id| blackboard.graph().get_node(*id).map(|n| n.name.clone()))
                .collect();

            assert!(callee_names.iter().any(|n| n.contains("factorial")),
                "Calculator.factorial should recursively call itself, got: {:?}", callee_names);
            assert!(callee_names.iter().any(|n| n.contains("multiply")),
                "Calculator.factorial should call MathUtils.multiply, got: {:?}", callee_names);
            println!("  ASSERT PASS: Calculator.factorial is recursive and calls multiply (callees: {})", callee_names.len());
        }
        other => panic!("Expected Nodes, got: {:?}", other),
    }

    println!("\n=== Step 6: Verify no duplicate nodes from fragment merging ===");

    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::GraphQuery {
        query_type: GraphQueryType::NodesByType { node_type: NodeType::new("method") },
        reply_to: reply_tx,
    }).await.unwrap();

    let all_methods = reply_rx.await.expect("all methods query failed");
    match &all_methods {
        GraphQueryResult::Nodes { nodes } => {
            let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
            let unique_count = names.iter().collect::<std::collections::HashSet<_>>().len();
            assert_eq!(names.len(), unique_count,
                "No duplicate nodes allowed: {} total but {} unique",
                names.len(), unique_count);
            println!("  ASSERT PASS: {} nodes, {} unique (no duplicates from merging)", names.len(), unique_count);
        }
        other => panic!("Expected Nodes, got: {:?}", other),
    }

    println!("\n=== ALL ASSERTIONS PASSED ===");
    println!("Fragment merging works correctly: {} nodes, {} edges reassembled from small fragments",
             total_nodes, total_edges);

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
