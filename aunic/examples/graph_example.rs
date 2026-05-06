use aunic::{WorkerManager, Orchestrator, GrpcServer, OrchestrationEvent, init_logger, GlobalBlackboard, Graph, NodeType, Relation, Confidence, Provenance};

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
    println!("3. Building a call graph in memory");
    println!("4. Querying the call graph");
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
    let graph = Arc::new(Graph::new());
    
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
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "analyze-jar".to_string(),
        interaction: "analyzeJar".to_string(),
        params: vec![jar_path.to_string_lossy().to_string()],
        reply_to: reply_tx,
    }).await.unwrap();

    match reply_rx.await {
        Ok(result) => {
            println!("Analysis result: {}", result);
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
        interaction: "listMethods".to_string(),
        params: vec![],
        reply_to: reply_tx,
    }).await.unwrap();

    let methods_result = reply_rx.await.unwrap_or_else(|_| "ERROR".to_string());
    let methods: Vec<String> = parse_methods(&methods_result);
    println!("Found {} methods", methods.len());
    for method in &methods {
        println!("  - {}", method);
    }

    println!("\n=== Step 3: Building call graph ===");
    let (reply_tx, reply_rx) = oneshot::channel();
    event_tx.send(OrchestrationEvent::SubmitTask {
        worker_id: "taie".to_string(),
        trace_id: "build-call-graph".to_string(),
        interaction: "buildCallGraph".to_string(),
        params: vec![],
        reply_to: reply_tx,
    }).await.unwrap();

    let call_graph_result = reply_rx.await.unwrap_or_else(|_| "ERROR".to_string());
    let edges = parse_call_graph(&call_graph_result);
    println!("Found {} call edges", edges.len());

    let prov = Provenance::new("Tai-e", "0.5.4", "call-graph-analysis")
        .with_environment("java");

    let mut node_name_to_id = std::collections::HashMap::new();
    let method_type = NodeType::new("method");

    for (caller, callee) in &edges {
        let caller_id = *node_name_to_id.entry(caller.clone()).or_insert_with(|| {
            graph.create_node(method_type.clone(), caller.clone())
        });
        
        let callee_id = *node_name_to_id.entry(callee.clone()).or_insert_with(|| {
            graph.create_node(method_type.clone(), callee.clone())
        });
        
        graph.create_edge(caller_id, callee_id, Relation::Calls, Confidence::Accurate, prov.clone());
    }

    println!("\nGraph statistics:");
    println!("  Nodes: {}", graph.node_count());
    println!("  Edges: {}", graph.edge_count());

    println!("\n=== Step 4: Querying call graph ===");
    
    let test_methods = vec![
        "com.example.graph.Calculator",
        "com.example.graph.DataProcessor",
        "com.example.graph.Main",
    ];

    for method_prefix in test_methods {
        let matches: Vec<_> = node_name_to_id.iter()
            .filter(|(name, _)| name.contains(method_prefix))
            .map(|(name, &id)| (name.clone(), id))
            .collect();
        
        for (method_name, node_id) in matches {
            println!("\nMethod: {}", method_name);
            
            let callers: Vec<String> = graph.predecessors(node_id)
                .iter()
                .filter_map(|id| graph.get_node(*id).map(|n| n.name))
                .collect();
            
            let callees: Vec<String> = graph.successors(node_id)
                .iter()
                .filter_map(|id| graph.get_node(*id).map(|n| n.name))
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

    println!("\n=== Step 5: Finding call paths ===");
    
    let main_matches: Vec<_> = node_name_to_id.iter()
        .filter(|(name, _)| name.contains("com.example.graph.Main") && name.contains("main"))
        .map(|(name, &id)| (name.clone(), id))
        .collect();
    
    let add_matches: Vec<_> = node_name_to_id.iter()
        .filter(|(name, _)| name.contains("com.example.graph.MathUtils") && name.contains("add"))
        .map(|(name, &id)| (name.clone(), id))
        .collect();
    
    if let (Some((main_name, main_id)), Some((add_name, add_id))) = (main_matches.first(), add_matches.first()) {
        if let Some(path) = graph.find_path(*main_id, *add_id) {
            println!("Path from {} to {}:", main_name, add_name);
            for node_id in &path {
                if let Some(node) = graph.get_node(*node_id) {
                    println!("  -> {}", node.name);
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

fn parse_methods(result: &str) -> Vec<String> {
    let mut methods = Vec::new();
    let in_methods = result.contains("METHODS_START");
    
    if !in_methods {
        return methods;
    }
    
    for line in result.lines() {
        if line == "METHODS_START" || line == "METHODS_END" {
            continue;
        }
        if !line.is_empty() {
            methods.push(line.to_string());
        }
    }
    
    methods
}

fn parse_call_graph(result: &str) -> Vec<(String, String)> {
    let mut edges = Vec::new();
    
    for line in result.lines() {
        if line == "CALL_GRAPH_START" || line == "CALL_GRAPH_END" {
            continue;
        }
        if line.contains(" -> ") {
            let parts: Vec<&str> = line.splitn(2, " -> ").collect();
            if parts.len() == 2 {
                edges.push((parts[0].to_string(), parts[1].to_string()));
            }
        }
    }
    
    edges
}
