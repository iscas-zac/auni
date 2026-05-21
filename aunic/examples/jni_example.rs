use std::sync::Arc;
use std::path::Path;

use aunic::{
    GlobalBlackboard, NodeType, init_logger, KShortestPathsResult,
    ExecutorRegistry, ExecutionDag, ExecutorTaskConfig,
    GraphSearchExecutor,
    run_dag, Executor, load_executors_from_toml,
};

fn main() {
    init_logger(true, None);

    println!("=== JNI Example: Cross-Language Call Path Analysis ===");
    println!();
    println!("This example demonstrates:");
    println!("1. Loading executors from TOML config with declared inputs/outputs");
    println!("2. DAG construction from data dependencies");
    println!("3. Topological execution order with incremental checking");
    println!("4. Finding K shortest call paths between two functions");
    println!();

    let config_path = Path::new("examples/jni_example/jni.toml");
    let blackboard = Arc::new(GlobalBlackboard::new());

    println!("=== Step 1: Load executors from TOML ===");
    println!("  Config: {:?}", config_path);

    let (mut registry, task_configs) = load_executors_from_toml(config_path)
        .expect("Failed to load executor config");

    for name in registry.names() {
        let executor = registry.get(&name).unwrap();
        let desc = executor.descriptor();
        println!("  [{}] type={} version={} incremental={} spawn_thread={}",
            desc.name, desc.executor_type, desc.version, desc.incremental, desc.spawn_thread);
        if desc.inputs.is_empty() {
            println!("    inputs: (none)");
        } else {
            println!("    inputs:");
            for input in &desc.inputs {
                let from_str = input.from.as_ref().map(|f| format!(" (from: {})", f)).unwrap_or_default();
                match &input.data_type {
                    aunic::DataType::SourceCode { languages } => {
                        println!("      - {}{}: SourceCode {{ languages: [{}] }}", input.name, from_str, languages.join(", "));
                    }
                    aunic::DataType::GraphNodes { node_types } => {
                        println!("      - {}{}: GraphNodes {{ node_types: [{}] }}", input.name, from_str, node_types.join(", "));
                    }
                    aunic::DataType::GraphEdges { relations } => {
                        println!("      - {}{}: GraphEdges {{ relations: [{}] }}", input.name, from_str, relations.join(", "));
                    }
                    aunic::DataType::QueryResult => {
                        println!("      - {}{}: QueryResult", input.name, from_str);
                    }
                    aunic::DataType::Custom(s) => {
                        println!("      - {}{}: Custom({})", input.name, from_str, s);
                    }
                }
            }
        }
        if desc.outputs.is_empty() {
            println!("    outputs: (none)");
        } else {
            println!("    outputs:");
            for output in &desc.outputs {
                match &output.data_type {
                    aunic::DataType::SourceCode { languages } => {
                        println!("      - {}: SourceCode {{ languages: [{}] }}", output.name, languages.join(", "));
                    }
                    aunic::DataType::GraphNodes { node_types } => {
                        println!("      - {}: GraphNodes {{ node_types: [{}] }}", output.name, node_types.join(", "));
                    }
                    aunic::DataType::GraphEdges { relations } => {
                        println!("      - {}: GraphEdges {{ relations: [{}] }}", output.name, relations.join(", "));
                    }
                    aunic::DataType::QueryResult => {
                        println!("      - {}: QueryResult", output.name);
                    }
                    aunic::DataType::Custom(s) => {
                        println!("      - {}: Custom({})", output.name, s);
                    }
                }
            }
        }
    }

    println!("\n=== Step 2: Build DAG from data dependencies ===");

    let dag = ExecutionDag::build(&registry).expect("Failed to build DAG");

    println!("  Execution order:");
    for (level, executors) in dag.execution_order().iter().enumerate() {
        println!("    Level {}: {}", level, executors.join(", "));
    }

    for name in registry.names() {
        let deps = dag.dependencies_of(&name);
        let dependents = dag.dependents_of(&name);
        println!("  [{}] depends on: {:?}, depended by: {:?}", name, deps, dependents);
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
        if let Some(err) = &output.error {
            println!("    Error: {}", err);
        }
        match &output.provenance {
            Some(prov) => {
                println!("    Provenance:");
                println!("      id: {}", prov.id);
                println!("      timestamp: {}", prov.timestamp);
                println!("      executor: {} v{} ({})", prov.tool_name, prov.tool_version, prov.compilation_phase);
                println!("      command: {}", prov.command);
                if !prov.source_hashes.is_empty() {
                    println!("      source_hashes:");
                    for (path, hash) in &prov.source_hashes {
                        println!("        {} -> {}", path, hash);
                    }
                }
                if let Some(commit) = &prov.git_commit {
                    println!("      git_commit: {}", &commit[..8.min(commit.len())]);
                }
                if !prov.dependency_ids.is_empty() {
                    println!("      dependency_ids: [{}]", prov.dependency_ids.join(", "));
                }
                if !prov.toolchain_version.is_empty() {
                    println!("      toolchain_version: {}", prov.toolchain_version);
                }
            }
            None => {
                println!("    Provenance: (none)");
            }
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
    println!("  Function nodes (C/C++, {}):", func_nodes.len());
    for node in &func_nodes {
        println!("    - {}", node.name);
    }

    let method_type = NodeType::new("method");
    let method_nodes = graph.find_nodes_by_type(&method_type);
    println!("  Method nodes (Java, {}):", method_nodes.len());
    for node in &method_nodes {
        println!("    - {}", node.name);
    }

    let jni_functions: Vec<_> = func_nodes.iter()
        .filter(|n| n.name.contains("Java_com_example"))
        .collect();
    assert_eq!(jni_functions.len(), 4, "Should find 4 JNI native functions, got {}", jni_functions.len());
    println!("  ASSERT PASS: {} JNI native functions found", jni_functions.len());

    println!("\n=== Step 5: Show call edges ===");
    let call_edges = graph.find_edges_by_relation(aunic::Relation::Calls);
    println!("  Call edges ({}):", call_edges.len());
    for edge in &call_edges {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
        println!("    {} --[calls]--> {}", from_name, to_name);
    }

    println!("\n=== Step 6: Find K shortest call paths using GraphSearchExecutor ===");

    let searcher = GraphSearchExecutor::new("search", "0.1.0");

    let k = 10;
    let queries: Vec<(&str, &str)> = vec![
        ("processData", "Java_com_example_jni_NativeCalculator_add"),
        ("formatResult", "Java_com_example_jni_NativeCalculator_processString"),
        ("main", "Java_com_example_jni_NativeCalculator_computeFactorial"),
    ];

    for (from, to) in &queries {
        println!("\n  Query: {} --calls--> {} (top {})", from, to, k);
        match searcher.find_k_shortest_paths_by_name(&blackboard, from, to, k) {
            Some(result) => {
                println!("  Result: {}", searcher.format_k_shortest_paths(&blackboard, &result, from, to));
            }
            None => {
                println!("  Result: UNREACHABLE - Could not find nodes for '{}' or '{}' in graph", from, to);
            }
        }
    }

    println!("\n  Query: unreachable_test --calls--> nonexistent (top 10)");
    let result = KShortestPathsResult {
        paths: Vec::new(),
        unreachable: true,
    };
    println!("  Result: {}", searcher.format_k_shortest_paths(&blackboard, &result, "unreachable_test", "nonexistent"));

    println!("\n=== ALL STEPS COMPLETED ===");
    println!("JNI demo: {} nodes, {} edges", total_nodes, total_edges);
}
