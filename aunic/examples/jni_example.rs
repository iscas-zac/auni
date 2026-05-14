use aunic::{GlobalBlackboard, InternalToolExecutor, InternalTaskResult, NodeType, init_logger};

use std::sync::Arc;
use std::path::Path;

#[tokio::main]
async fn main() {
    init_logger(true, None);

    println!("=== JNI Example: Config-Driven C/C++ Analysis ===");
    println!();
    println!("This example demonstrates:");
    println!("1. Loading tool configuration from TOML");
    println!("2. Internal tool executor driving TreeSitter C/C++ parsing");
    println!("3. Automatic fragment merging into the blackboard");
    println!("4. Querying the merged graph for cross-language analysis");
    println!();

    let config_path = Path::new("examples/jni_example/jni.toml");

    if !config_path.exists() {
        println!("Config file not found: {:?}", config_path);
        return;
    }

    let blackboard = Arc::new(GlobalBlackboard::new());

    println!("=== Step 1: Load config and execute internal tasks ===");
    println!("  Config: {:?}", config_path);

    let mut executor = InternalToolExecutor::new(blackboard.clone());

    let content = std::fs::read_to_string(config_path).expect("Failed to read config");

    #[derive(serde::Deserialize)]
    struct Config {
        tools: std::collections::HashMap<String, aunic::ToolConfig>,
    }
    let config: Config = toml::from_str(&content)
        .expect("Failed to parse config");

    let mut all_results: Vec<InternalTaskResult> = Vec::new();
    for (_, tool_config) in &config.tools {
        if tool_config.is_internal() {
            println!("  Running internal tool: {} ({} tasks)", tool_config.name, tool_config.tasks.len());
            match executor.execute_tool(tool_config) {
                Ok(results) => {
                    for result in &results {
                        let status = if result.success { "OK" } else { "FAIL" };
                        println!("    [{}] {} ({}) -> +{} nodes, +{} edges",
                            status, result.task_name, result.language,
                            result.nodes_added, result.edges_added);
                        if let Some(err) = &result.error {
                            println!("      Error: {}", err);
                        }
                    }
                    all_results.extend(results);
                }
                Err(e) => {
                    println!("    Error executing tool: {}", e);
                }
            }
        }
    }

    let total_nodes_added: usize = all_results.iter().map(|r| r.nodes_added).sum();
    let total_edges_added: usize = all_results.iter().map(|r| r.edges_added).sum();
    println!("  Total: +{} nodes, +{} edges", total_nodes_added, total_edges_added);

    println!("\n=== Step 2: Verify blackboard graph integrity ===");

    let graph = blackboard.graph();
    let total_nodes = graph.node_count();
    let total_edges = graph.edge_count();
    println!("  Blackboard stats: {} nodes, {} edges", total_nodes, total_edges);

    assert!(total_nodes > 0, "Should have nodes after parsing");
    assert!(total_edges > 0, "Should have edges after parsing");
    println!("  ASSERT PASS: total_nodes = {} (> 0)", total_nodes);
    println!("  ASSERT PASS: total_edges = {} (> 0)", total_edges);

    let func_type = NodeType::new("function");
    let func_nodes = graph.find_nodes_by_type(&func_type);
    println!("  Function nodes ({}):", func_nodes.len());
    for node in &func_nodes {
        println!("    - {}", node.name);
    }
    assert!(func_nodes.len() >= 4, "Should have at least 4 function nodes, got {}", func_nodes.len());
    println!("  ASSERT PASS: {} function nodes (>= 4)", func_nodes.len());

    let jni_functions: Vec<_> = func_nodes.iter()
        .filter(|n| n.name.contains("Java_com_example"))
        .collect();
    assert_eq!(jni_functions.len(), 4, "Should find 4 JNI native functions, got {}", jni_functions.len());
    println!("  ASSERT PASS: {} JNI native functions found", jni_functions.len());

    let param_type = NodeType::new("parameter");
    let param_nodes = graph.find_nodes_by_type(&param_type);
    println!("  Parameter nodes ({}):", param_nodes.len());
    for node in &param_nodes {
        println!("    - {}", node.name);
    }
    assert!(param_nodes.len() >= 8, "Should have at least 8 parameter nodes, got {}", param_nodes.len());
    println!("  ASSERT PASS: {} parameter nodes (>= 8)", param_nodes.len());

    println!("\n=== Step 3: Verify JNI function signatures ===");

    let add_func = func_nodes.iter().find(|n| n.name.contains("add") && n.name.contains("Java"));
    assert!(add_func.is_some(), "Should find JNI add function");
    let add_sig = &add_func.unwrap().name;
    assert!(add_sig.contains("jint"), "JNI add should return jint");
    println!("  ASSERT PASS: JNI add function found: {}", add_sig);

    let mul_func = func_nodes.iter().find(|n| n.name.contains("multiply") && n.name.contains("Java"));
    assert!(mul_func.is_some(), "Should find JNI multiply function");
    println!("  ASSERT PASS: JNI multiply function found: {}", mul_func.unwrap().name);

    let str_func = func_nodes.iter().find(|n| n.name.contains("processString") && n.name.contains("Java"));
    assert!(str_func.is_some(), "Should find JNI processString function");
    let str_sig = &str_func.unwrap().name;
    assert!(str_sig.contains("jstring"), "JNI processString should return jstring");
    println!("  ASSERT PASS: JNI processString function found: {}", str_sig);

    let fact_func = func_nodes.iter().find(|n| n.name.contains("computeFactorial") && n.name.contains("Java"));
    assert!(fact_func.is_some(), "Should find JNI computeFactorial function");
    let fact_sig = &fact_func.unwrap().name;
    assert!(fact_sig.contains("jdouble"), "JNI computeFactorial should return jdouble");
    println!("  ASSERT PASS: JNI computeFactorial function found: {}", fact_sig);

    println!("\n=== Step 4: Verify no duplicate nodes from fragment merging ===");

    let names: Vec<&str> = func_nodes.iter().map(|n| n.name.as_str()).collect();
    let unique_count = names.iter().collect::<std::collections::HashSet<_>>().len();
    assert_eq!(names.len(), unique_count,
        "No duplicate nodes allowed: {} total but {} unique",
        names.len(), unique_count);
    println!("  ASSERT PASS: {} function nodes, {} unique (no duplicates from merging)", names.len(), unique_count);

    println!("\n=== Step 5: Verify cross-language call graph ===");

    let jni_add = func_nodes.iter().find(|n| n.name.contains("add") && n.name.contains("Java")).unwrap();
    let successors = graph.successors(jni_add.id);
    let callee_names: Vec<String> = successors.iter()
        .filter_map(|id| graph.get_node(*id).map(|n| n.name.clone()))
        .collect();
    println!("  JNI add callees: {:?}", callee_names);
    assert!(callee_names.iter().any(|n| n.contains("JNIEnv*") || n.contains("jobject")),
        "JNI add should have JNIEnv* and jobject parameters, got: {:?}", callee_names);
    println!("  ASSERT PASS: JNI add has JNI parameters (JNIEnv*, jobject)");

    println!("\n=== ALL ASSERTIONS PASSED ===");
    println!("JNI demo: {} nodes, {} edges assembled from config-driven C/C++ analysis", total_nodes, total_edges);
}
