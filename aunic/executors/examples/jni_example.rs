use std::sync::Arc;
use std::path::Path;

use aunic::{
    GlobalBlackboard, NodeType, init_logger,
    ExecutorRegistry, ExecutionDag,
    run_dag, Executor,
};
use aunic_executors::{
    GraphSearchExecutor,
    load_executors_from_toml,
};

fn main() {
    init_logger(true, None);

    println!("=== JNI Example: Cross-Language Call Path Analysis ===");
    println!();
    println!("This example demonstrates:");
    println!("1. Loading executors from TOML config with declared inputs/outputs");
    println!("2. DAG construction from data dependencies");
    println!("3. Topological execution order with incremental checking");
    println!("4. Finding shortest call path with cycle detection");
    println!();

    let root = std::env::current_dir().unwrap_or_default();
    let project_root = if root.file_name().map(|n| n == "aunic").unwrap_or(false) {
        root.parent().unwrap_or(&root).to_path_buf()
    } else {
        root.clone()
    };
    unsafe { std::env::set_var("AUNI_PROJECT_ROOT", &project_root); }
    let config_path = project_root.join("aunic").join("executors").join("examples").join("jni_example").join("jni.toml");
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
        if let Some(ref prov) = output.provenance {
            println!("    provenance: tool={} v={} phase={} ts={}",
                prov.tool_name, prov.tool_version, prov.compilation_phase, prov.timestamp);
            if !prov.source_hashes.is_empty() {
                println!("    source_hashes: {:?}", prov.source_hashes);
            }
            if let Some(ref deps) = prov.tool_dependencies {
                println!("    tool_dependencies: {}", deps);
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

    println!("\n=== Step 5: Find shortest call paths ===");

    let searcher = GraphSearchExecutor::new("search", "0.1.0");

    let queries: Vec<(&str, &str)> = vec![
        ("processData", "Java_com_example_jni_NativeCalculator_add"),
        ("formatResult", "Java_com_example_jni_NativeCalculator_processString"),
        ("main", "Java_com_example_jni_NativeCalculator_computeFactorial"),
    ];

    for (from, to) in &queries {
        println!("\n  Query: {} --calls--> {}", from, to);
        match searcher.find_path_by_name(&blackboard, from, to) {
            Some(rp) => {
                println!("  Shortest: {}", rp.format_short(graph));
                if !rp.cycles.is_empty() {
                    println!("  With cycles: {}", rp.format_with_cycles(graph));
                    println!("  Length: {}, Available cycles: {}", rp.length(), rp.cycles.len());
                } else {
                    println!("  Length: {}, No cycles", rp.length());
                }
            }
            None => {
                println!("  UNREACHABLE");
            }
        }
    }

    println!("\n=== ALL STEPS COMPLETED ===");
    println!("JNI demo: {} nodes, {} edges", total_nodes, total_edges);
}
