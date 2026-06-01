use std::sync::Arc;

use aunic::{
    GlobalBlackboard, NodeType, Relation, init_logger,
    ExecutionDag,
    run_dag,
};
use aunic_executors::{
    GraphSearchExecutor,
    load_executors_from_toml,
};

fn main() {
    init_logger(true, None);

    println!("=== Network Communication Example: Cross-Service Call Path Analysis ===");
    println!();
    println!("This example demonstrates:");
    println!("1. Loading executors from TOML config (all external Python tools)");
    println!("2. DAG construction from data dependencies");
    println!("3. Detecting command-line invocations (subprocess.run, os.system, etc.)");
    println!("4. Detecting port bindings and connections (socket.bind, socket.connect, etc.)");
    println!("5. Finding cross-service call paths through network edges");
    println!();

    let root = std::env::current_dir().unwrap_or_default();
    let project_root = if root.file_name().map(|n| n == "aunic").unwrap_or(false) {
        root.parent().unwrap_or(&root).to_path_buf()
    } else {
        root.clone()
    };
    unsafe { std::env::set_var("AUNI_PROJECT_ROOT", &project_root); }
    let config_path = project_root.join("aunic").join("executors").join("examples").join("network_example").join("network.toml");
    let blackboard = Arc::new(GlobalBlackboard::new());

    println!("=== Step 1: Load executors from TOML ===");
    println!("  Config: {:?}", config_path);

    let (mut registry, task_configs) = load_executors_from_toml(&config_path)
        .expect("Failed to load executor config");

    for name in registry.names() {
        let executor = registry.get(&name).unwrap();
        let desc = executor.descriptor();
        println!("  [{}] type={} version={} incremental={} spawn_thread={}",
            desc.name, desc.executor_type, desc.version, desc.incremental, desc.spawn_thread);
    }

    println!("\n=== Step 2: Build DAG from data dependencies ===");

    let dag = ExecutionDag::build(&registry).expect("Failed to build DAG");

    println!("  Execution order:");
    for (level, executors) in dag.execution_order().iter().enumerate() {
        println!("    Level {}: {}", level, executors.join(", "));
    }

    println!("\n=== Step 3: Execute DAG ===");

    let outputs = run_dag(&mut registry, blackboard.clone(), task_configs)
        .expect("DAG execution failed");

    let total_nodes: usize = outputs.iter().map(|o| o.nodes_added).sum();
    let total_edges: usize = outputs.iter().map(|o| o.edges_added).sum();

    for output in &outputs {
        let status = if output.success { "OK" } else { "FAIL" };
        println!("  [{}] {} -> +{} nodes, +{} edges",
            status, output.task_name, output.nodes_added, output.edges_added);
        if let Some(ref err) = output.error {
            println!("    error: {}", err);
        }
        if let Some(ref prov) = output.provenance {
            println!("    provenance: tool={} v={} phase={} ts={}",
                prov.tool_name, prov.tool_version, prov.compilation_phase, prov.timestamp);
        }
    }

    println!("  Total: +{} nodes, +{} edges", total_nodes, total_edges);

    println!("\n=== Step 4: Verify graph integrity ===");

    let graph = blackboard.graph();
    let total_nodes = graph.node_count();
    let total_edges = graph.edge_count();
    println!("  Graph stats: {} nodes, {} edges", total_nodes, total_edges);

    assert!(total_nodes > 0, "Should have nodes after parsing");
    assert!(total_edges > 0, "Should have edges after parsing");

    let func_type = NodeType::new("function");
    let func_nodes = graph.find_nodes_by_type(&func_type);
    println!("  Function nodes ({}):", func_nodes.len());
    for node in &func_nodes {
        println!("    - {}", node.name);
    }

    let method_type = NodeType::new("method");
    let method_nodes = graph.find_nodes_by_type(&method_type);
    println!("  Method nodes ({}):", method_nodes.len());
    for node in &method_nodes {
        println!("    - {}", node.name);
    }

    let port_type = NodeType::new("port");
    let port_nodes = graph.find_nodes_by_type(&port_type);
    println!("  Port nodes ({}):", port_nodes.len());
    for node in &port_nodes {
        println!("    - {}", node.name);
    }

    let cmd_type = NodeType::new("command");
    let cmd_nodes = graph.find_nodes_by_type(&cmd_type);
    println!("  Command nodes ({}):", cmd_nodes.len());
    for node in &cmd_nodes {
        println!("    - {}", node.name);
    }

    println!("\n=== Step 5: Analyze edge types ===");

    let call_edges = graph.find_edges_by_relation(Relation::Calls);
    println!("  'calls' edges: {}", call_edges.len());

    let command_call_edges = graph.find_edges_by_relation(Relation::CommandCall);
    println!("  'command_call' edges: {}", command_call_edges.len());
    for edge in &command_call_edges {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
        println!("    {} --command_call--> {} [{}]", from_name, to_name, edge.confidence.as_str());
    }

    let port_bind_edges = graph.find_edges_by_relation(Relation::PortBind);
    println!("  'port_bind' edges: {}", port_bind_edges.len());
    for edge in &port_bind_edges {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
        println!("    {} --port_bind--> {} [{}]", from_name, to_name, edge.confidence.as_str());
    }

    let port_connect_edges = graph.find_edges_by_relation(Relation::PortConnect);
    println!("  'port_connect' edges: {}", port_connect_edges.len());
    for edge in &port_connect_edges {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
        println!("    {} --port_connect--> {} [{}]", from_name, to_name, edge.confidence.as_str());
    }

    println!("\n=== Step 6: Find cross-service call paths ===");

    let searcher = GraphSearchExecutor::new("search", "0.1.0");

    let queries: Vec<(&str, &str)> = vec![
        ("DataClient.fetch_and_process", "port:8080"),
        ("DataClient.run_analysis_script", "cmd:python"),
        ("DataServer.start", "port:8080"),
    ];

    for (from, to) in &queries {
        println!("\n  Query: {} --???--> {}", from, to);
        match searcher.find_path_by_name(&blackboard, from, to) {
            Some(rp) => {
                println!("  Shortest: {}", rp.format_short(graph));
                if !rp.cycles.is_empty() {
                    println!("  With cycles: {}", rp.format_with_cycles(graph));
                }
                println!("  Length: {}, Cycles: {}", rp.length(), rp.cycles.len());

                let path_edges: Vec<String> = rp.base.windows(2)
                    .filter_map(|w| {
                        let from_id = w[0];
                        let to_id = w[1];
                        graph.outgoing_edges(from_id).iter()
                            .find(|e| e.to == to_id)
                            .map(|e| e.relation.as_str().to_string())
                    })
                    .collect();
                println!("  Edge types on path: {}", path_edges.join(" -> "));
            }
            None => {
                println!("  UNREACHABLE");
            }
        }
    }

    println!("\n=== Step 7: Network topology summary ===");

    let mut server_ports: Vec<String> = port_bind_edges.iter()
        .filter_map(|e| graph.get_node(e.to).map(|n| n.name.clone()))
        .collect();
    server_ports.sort();
    server_ports.dedup();

    let mut client_ports: Vec<String> = port_connect_edges.iter()
        .filter_map(|e| graph.get_node(e.to).map(|n| n.name.clone()))
        .collect();
    client_ports.sort();
    client_ports.dedup();

    println!("  Server binds to: {}", server_ports.join(", "));
    println!("  Client connects to: {}", client_ports.join(", "));

    let shared_ports: Vec<&str> = server_ports.iter()
        .filter(|p| client_ports.contains(p))
        .map(|s| s.as_str())
        .collect();

    if !shared_ports.is_empty() {
        println!("  Shared ports (client-server links): {}", shared_ports.join(", "));
        for port_name in &shared_ports {
            let port_nodes = graph.find_nodes_by_name(port_name);
            if let Some(port_node) = port_nodes.first() {
                let binders: Vec<String> = graph.incoming_edges(port_node.id).iter()
                    .filter(|e| e.relation == Relation::PortBind)
                    .filter_map(|e| graph.get_node(e.from).map(|n| n.name.split('(').next().unwrap_or(&n.name).to_string()))
                    .collect();
                let connectors: Vec<String> = graph.incoming_edges(port_node.id).iter()
                    .filter(|e| e.relation == Relation::PortConnect)
                    .filter_map(|e| graph.get_node(e.from).map(|n| n.name.split('(').next().unwrap_or(&n.name).to_string()))
                    .collect();
                println!("    Port {}: bound by [{}], connected by [{}]",
                    port_name, binders.join(", "), connectors.join(", "));
            }
        }
    }

    println!("\n=== ALL STEPS COMPLETED ===");
    println!("Network demo: {} nodes, {} edges ({} calls, {} command_call, {} port_bind, {} port_connect)",
        total_nodes, total_edges,
        call_edges.len(), command_call_edges.len(),
        port_bind_edges.len(), port_connect_edges.len());
}
