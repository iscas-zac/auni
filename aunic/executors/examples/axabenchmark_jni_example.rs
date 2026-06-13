use std::sync::Arc;

use aunic::{
    GlobalBlackboard, NodeType, init_logger,
    ExecutionDag,
    run_dag,
    GraphCache,
};
use aunic_executors::{
    load_executors_from_toml,
};

fn main() {
    init_logger(true, None);

    println!("=== AXABenchmark JNI Example: PointsTo Verification ===");
    println!();
    println!("This example parses all JNI-related Java/C sources from AXABenchmark,");
    println!("builds a cross-language call graph, and verifies PointsTo annotations.");
    println!();

    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let project_root = manifest_dir.parent().and_then(|p| p.parent()).unwrap_or(&manifest_dir);
    unsafe { std::env::set_var("AUNI_PROJECT_ROOT", project_root); }
    let config_path = manifest_dir.join("examples").join("axabenchmark_jni_example").join("axabenchmark_jni.toml");

    println!("=== Step 1: Load executors from TOML ===");
    println!("  Config: {:?}", config_path);

    let (mut registry, task_configs, cache_config) = load_executors_from_toml(&config_path)
        .expect("Failed to load executor config");

    // Set up blackboard with optional cache
    let blackboard = if let Some(ref cc) = cache_config {
        let db_path = cc.db_path.as_ref().map(|p| std::path::PathBuf::from(p))
            .unwrap_or_else(|| project_root.join(".auni").join("cache.db"));
        println!("  Cache: enabled, db={}", db_path.display());
        let cache = GraphCache::open(&db_path)
            .expect("Failed to open cache database");
        // Task-level incremental: graph starts empty, tasks will load from cache as needed
        let bb = Arc::new(GlobalBlackboard::with_cache(cache));
        println!("  Cache: task-level incremental enabled");
        bb
    } else {
        println!("  Cache: disabled");
        Arc::new(GlobalBlackboard::new())
    };

    for name in registry.names() {
        let executor = registry.get(&name).unwrap();
        let desc = executor.descriptor();
        println!("  [{}] type={} version={}",
            desc.name, desc.executor_type, desc.version);
    }

    println!("\n=== Step 2: Build DAG from data dependencies ===");

    let dag = ExecutionDag::build(&registry).expect("Failed to build DAG");

    println!("  Execution order:");
    for (level, executors) in dag.execution_order().iter().enumerate() {
        println!("    Level {}: {}", level, executors.join(", "));
    }

    println!("\n=== Step 3: Execute DAG (full CFG scan) ===");

    let outputs = run_dag(&mut registry, blackboard.clone(), task_configs)
        .expect("DAG execution failed");

    let total_nodes: usize = outputs.iter().map(|o| o.nodes_added).sum();
    let total_edges: usize = outputs.iter().map(|o| o.edges_added).sum();

    for output in &outputs {
        let status = if output.success { "OK" } else { "FAIL" };
        println!("  [{}] {} -> +{} nodes, +{} edges",
            status, output.task_name, output.nodes_added, output.edges_added);
        if let Some(ref err) = output.error {
            println!("    ERROR: {}", err);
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
    println!("  Function nodes (C, {}):", func_nodes.len());
    for node in &func_nodes {
        println!("    - {}", node.name);
    }

    let method_type = NodeType::new("method");
    let method_nodes = graph.find_nodes_by_type(&method_type);
    println!("  Method nodes (Java, {}):", method_nodes.len());
    for node in &method_nodes {
        println!("    - {}", node.name);
    }

    let jni_funcs: Vec<_> = func_nodes.iter()
        .filter(|n| n.name.starts_with("Java_org_opalj"))
        .collect();
    println!("  JNI native functions ({}):", jni_funcs.len());
    for node in &jni_funcs {
        println!("    - {}", node.name);
    }

    let calls_edges = graph.find_edges_by_relation(aunic::Relation::calls());
    let cross_lang_calls: Vec<_> = calls_edges.iter()
        .filter(|edge| {
            let from_type = graph.get_node(edge.from).map(|n| n.node_type.as_str().to_string()).unwrap_or_default();
            let to_type = graph.get_node(edge.to).map(|n| n.node_type.as_str().to_string()).unwrap_or_default();
            from_type != to_type
        })
        .collect();
    println!("  Cross-language call edges ({}):", cross_lang_calls.len());
    for edge in &cross_lang_calls {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
        let from_type = graph.get_node(edge.from).map(|n| n.node_type.as_str().to_string()).unwrap_or_default();
        let to_type = graph.get_node(edge.to).map(|n| n.node_type.as_str().to_string()).unwrap_or_default();
        println!("    {} ({}) --calls--> {} ({})", from_name, from_type, to_name, to_type);
    }

    println!("\n=== Step 5: PointsTo analysis results ===");
    println!();

    let mut total_details = 0usize;
    for output in &outputs {
        if let Some(details_json) = output.artifacts.get("pointsto_details") {
            let details: Vec<aunic_executors::pointsto_executor::PointsToEdgeDetail> =
                serde_json::from_str(details_json).unwrap_or_default();
            if details.is_empty() {
                continue;
            }
            total_details += details.len();
            println!("  PointsTo edges ({}):", details.len());
            for detail in &details {
                println!("    {}", detail);
            }
            println!();
        }
    }
    if total_details == 0 {
        let pointsto_edges = graph.find_edges_by_relation(aunic::Relation::points_to());
        println!("  PointsTo edges ({}):", pointsto_edges.len());
        for edge in &pointsto_edges {
            let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_else(|| format!("{:?}", edge.from));
            let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_else(|| format!("{:?}", edge.to));
            let conf = match edge.confidence {
                aunic::Confidence::Must => "Must",
                aunic::Confidence::May => "May",
                aunic::Confidence::Accurate => "Accurate",
                aunic::Confidence::MustNot => "MustNot",
                aunic::Confidence::Probably => "Probably",
            };
            println!("    {} --pointsto[{}]--> {}", from_name, conf, to_name);
        }
    }

    let mut total_verified = 0usize;
    let mut total_passed = 0usize;
    let mut total_failed = 0usize;

    for output in &outputs {
        if let Some(verification_json) = output.artifacts.get("verification") {
            let results: Vec<aunic_executors::pointsto_executor::PointsToVerificationResult> =
                serde_json::from_str(verification_json).unwrap_or_default();
            if results.is_empty() {
                continue;
            }
            println!("  Verification for '{}':", output.task_name);
            for result in &results {
                total_verified += 1;
                let status = if result.matched {
                    total_passed += 1;
                    "PASS"
                } else {
                    total_failed += 1;
                    "FAIL"
                };
                println!("    [{}] {}", status, result.annotation);
                println!("      Expected: {:?}", result.expected);
                println!("      Computed: {:?}", result.computed);
                println!("      {}", result.details);
            }
            println!();
        }
    }

    println!("=== Summary ===");
    println!("  Total annotations verified: {}", total_verified);
    println!("  Passed: {}", total_passed);
    println!("  Failed: {}", total_failed);
    println!("  Graph: {} nodes, {} edges", total_nodes, total_edges);

    // Manually persist cache and show stats
    if let Err(e) = blackboard.persist_to_cache() {
        println!("  Cache persist failed: {}", e);
    } else if blackboard.has_cache() {
        let graph = blackboard.graph();
        println!("\n=== Cache ===");
        println!("  Persisted: {} nodes, {} edges", graph.node_count(), graph.edge_count());
        if let Some(cache) = blackboard.cache() {
            if let Ok(stats) = cache.stats() {
                println!("  Task results: {} tasks cached", stats.task_count);
            }
        }
    }

    println!("\n=== ALL STEPS COMPLETED ===");
}
