use std::sync::Arc;

use aunic::{
    GlobalBlackboard, NodeType, init_logger,
    ExecutionDag,
    run_dag,
};
use aunic_executors::{
    GraphSearchExecutor, CfgPathExecutor,
    load_executors_from_toml,
    cfg_feasibility::{
        analyze_paths_feasibility, analyze_path_feasibility,
        BranchSide, FeasibilityStatus,
    },
};

fn main() {
    init_logger(true, None);

    println!("=== CFG Path Example: Intra-Function Control Flow Path Analysis ===");
    println!();
    println!("This example demonstrates:");
    println!("1. Loading executors from TOML (including CFG analyzer + path search)");
    println!("2. Building call graph + CFG combined DAG");
    println!("3. Topological execution: parse -> link -> build CFG -> search paths");
    println!("4. Finding instruction-level paths through branches and loops");
    println!("5. Tracing path from Java method entry to JNI native call");
    println!();

    let root = std::env::current_dir().unwrap_or_default();
    let project_root = if root.file_name().map(|n| n == "aunic").unwrap_or(false) {
        root.parent().unwrap_or(&root).to_path_buf()
    } else {
        root.clone()
    };
    unsafe { std::env::set_var("AUNI_PROJECT_ROOT", &project_root); }
    let config_path = project_root.join("aunic").join("executors").join("examples").join("cfg_path_example").join("cfg_path.toml");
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
        if !output.artifacts.is_empty() {
            for (key, value) in &output.artifacts {
                if key == "instructions" && value.len() > 200 {
                    println!("    artifact: {} = {}...", key, &value[..200]);
                } else {
                    println!("    artifact: {} = {}", key, value);
                }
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

    let bb_type = NodeType::new("basic_block");
    let bb_nodes = graph.find_nodes_by_type(&bb_type);
    println!("  Basic block nodes ({}):", bb_nodes.len());
    for node in &bb_nodes {
        println!("    - {}", node.name);
    }

    let instr_type = NodeType::new("instruction");
    let instr_nodes = graph.find_nodes_by_type(&instr_type);
    println!("  Instruction nodes ({}):", instr_nodes.len());
    if instr_nodes.len() <= 30 {
        for node in &instr_nodes {
            println!("    - {}", node.name);
        }
    } else {
        for node in &instr_nodes[..15] {
            println!("    - {}", node.name);
        }
        println!("    ... ({} more)", instr_nodes.len() - 15);
    }

    let cf_edges = graph.find_edges_by_relation(aunic::Relation::ControlFlow);
    println!("  Control flow edges: {}", cf_edges.len());

    println!("\n=== Step 5: Call-graph level path search (existing) ===");

    let searcher = GraphSearchExecutor::new("search", "0.1.0");

    let call_queries: Vec<(&str, &str)> = vec![
        ("analyzePath", "Java_com_example_cfg_PathAnalyzer_classifyValue"),
        ("processWithFallback", "Java_com_example_cfg_PathAnalyzer_iterativeSqrt"),
        ("processWithFallback", "Java_com_example_cfg_PathAnalyzer_dispatchCommand"),
    ];

    for (from, to) in &call_queries {
        println!("\n  Call-graph query: {} --calls--> {}", from, to);
        match searcher.find_path_by_name(&blackboard, from, to) {
            Some(rp) => {
                println!("  Shortest: {}", rp.format_short(graph));
                println!("  Length: {}, Cycles: {}", rp.length(), rp.cycles.len());
            }
            None => {
                println!("  UNREACHABLE");
            }
        }
    }

    println!("\n=== Step 6: CFG-level path search (new granularity) ===");
    println!();
    println!("  Tracing instruction-level path from function entry");
    println!("  through branches and loops to a specific call site.");
    println!("  (with 5s timeout per query)");
    println!();

    let cfg_searcher = CfgPathExecutor::new("cfg_search", "0.1.0")
        .with_timeout(10000)
        .with_max_paths(50)
        .with_max_depth(128)
        .with_max_call_depth(4);

    let cfg_queries: Vec<(&str, &str, &str)> = vec![
        ("analyzePath", "classifyValue", "shortest"),
        ("processWithFallback", "iterativeSqrt", "all_paths"),
        ("processWithFallback", "dispatchCommand", "shortest"),
        ("main", "analyzePath", "shortest"),
    ];

    for (from, to, strategy) in &cfg_queries {
        println!("  CFG query: {} --cfg--> {} [{}]", from, to, strategy);
        let result = cfg_searcher.find_cfg_paths(&blackboard, from, to, strategy);
        if result.timed_out {
            println!("    TIMEOUT after {} nodes explored", result.explored_nodes);
        }
        if result.paths.is_empty() {
            println!("    UNREACHABLE (explored {} nodes)", result.explored_nodes);
        } else {
            println!("    Found {} path(s), explored {} nodes", result.paths.len(), result.explored_nodes);
            for (i, path) in result.paths.iter().enumerate() {
                if i >= 5 { break; }
                println!("    Path {}: {} ({} BBs)", i + 1,
                    path.bb_sequence.join(" -> "),
                    path.bb_sequence.len());
                if !path.instruction_details.is_empty() {
                    println!("      Instructions:");
                    for detail in &path.instruction_details {
                        let short_id = detail.id.split("__").last().unwrap_or(&detail.id);
                        let file_str = detail.file.as_ref().map(|f| {
                            let path = std::path::Path::new(f);
                            path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone())
                        }).unwrap_or_default();
                        let start_str = match (detail.start_line, detail.start_column, detail.start_offset) {
                            (Some(line), Some(col), Some(off)) =>
                                format!("L{}:C{} (@{})", line + 1, col + 1, off),
                            (Some(line), _, _) => format!("L{}", line + 1),
                            _ => "no loc".to_string(),
                        };
                        let end_str = match (detail.end_line, detail.end_column, detail.end_offset) {
                            (Some(line), Some(col), Some(off)) =>
                                format!("L{}:C{} (@{})", line + 1, col + 1, off),
                            _ => "?".to_string(),
                        };
                        let text_info = if detail.text.is_empty() {
                            String::new()
                        } else {
                            let short_text = detail.text.split('(').next().unwrap_or(&detail.text);
                            format!(" -> {}", short_text)
                        };
                        let file_prefix = if file_str.is_empty() { String::new() } else { format!("{}:", file_str) };
                        println!("        {}{} [{}] {}-{} ({}{})", file_prefix, short_id, detail.kind, start_str, end_str, detail.kind, text_info);
                    }
                }
            }
        }
        println!();
    }

    println!("=== Step 7: Diagnose graph structure for interprocedural search ===");
    println!();

    let calls_edges = graph.find_edges_by_relation(aunic::Relation::Calls);
    println!("  All 'calls' edges ({}):", calls_edges.len());
    for edge in &calls_edges {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_else(|| format!("{:?}", edge.from));
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_else(|| format!("{:?}", edge.to));
        println!("    {} --calls--> {}", from_name, to_name);
    }

    println!();
    println!("  Checking for 'strcmp' node:");
    let strcmp_nodes = graph.find_nodes_by_name("strcmp");
    for node in &strcmp_nodes {
        println!("    Found: id={} type={} name={}", node.id.0, node.node_type.as_str(), node.name);
    }
    if strcmp_nodes.is_empty() {
        let partial: Vec<_> = graph.find_nodes_by_type(&NodeType::new("function"))
            .into_iter()
            .filter(|n| n.name.contains("strcmp") || n.name.contains("str"))
            .collect();
        println!("    No exact match. Partial matches:");
        for node in &partial {
            println!("      id={} type={} name={}", node.id.0, node.node_type.as_str(), node.name);
        }
    }

    println!();
    println!("  Checking for 'dispatchCommand' nodes:");
    let dc_nodes: Vec<_> = graph.find_nodes_by_type(&NodeType::new("method"))
        .into_iter()
        .filter(|n| n.name.contains("dispatchCommand"))
        .collect();
    for node in &dc_nodes {
        println!("    Method: id={} name={}", node.id.0, node.name);
        for edge in graph.outgoing_edges(node.id) {
            let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_else(|| format!("{:?}", edge.to));
            println!("      --{}--> {}", edge.relation.as_str(), to_name);
        }
    }
    let dc_func_nodes: Vec<_> = graph.find_nodes_by_type(&NodeType::new("function"))
        .into_iter()
        .filter(|n| n.name.contains("dispatchCommand"))
        .collect();
    for node in &dc_func_nodes {
        println!("    Function: id={} name={}", node.id.0, node.name);
        for edge in graph.outgoing_edges(node.id) {
            let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_else(|| format!("{:?}", edge.to));
            println!("      --{}--> {}", edge.relation.as_str(), to_name);
        }
    }

    println!();
    println!("  Checking C function CFG entries:");
    for node in &func_nodes {
        println!("    Function: {}", node.name);
        for edge in graph.outgoing_edges(node.id) {
            if edge.relation == aunic::Relation::Contains {
                let child_name = graph.get_node(edge.to).map(|n| format!("{} [{}]", n.name, n.node_type.as_str())).unwrap_or_default();
                println!("      contains: {}", child_name);
            }
        }
    }

    println!("\n=== Step 8: Interprocedural cross-language path search ===");
    println!();
    println!("  Tracing deep paths across function and language boundaries:");
    println!("  - main (Java) -> processWithFallback (Java) -> dispatchCommand (Java->C via JNI) -> strcmp (C)");
    println!();

    let deep_queries: Vec<(&str, &str, &str)> = vec![
        ("main", "strcmp", "shortest"),
        ("main", "dispatchCommand", "shortest"),
        ("processWithFallback", "strcmp", "shortest"),
        ("dispatchCommand", "strcmp", "all_paths"),
    ];

    for (from, to, strategy) in &deep_queries {
        println!("  Deep query: {} --interprocedural--> {} [{}]", from, to, strategy);
        let result = cfg_searcher.find_interprocedural_cfg_paths(&blackboard, from, to, strategy);
        if result.timed_out {
            println!("    TIMEOUT after {} nodes explored", result.explored_nodes);
        }
        if result.paths.is_empty() {
            println!("    UNREACHABLE (explored {} nodes)", result.explored_nodes);
        } else {
            println!("    Found {} path(s), explored {} nodes", result.paths.len(), result.explored_nodes);
            for (i, path) in result.paths.iter().enumerate() {
                if i >= 3 { break; }
                println!("    Path {}: ({} BBs)", i + 1, path.bb_sequence.len());
                if !path.instruction_details.is_empty() {
                    println!("      Execution trace (instruction-level):");
                    for detail in &path.instruction_details {
                        let short_id = detail.id.split("__").last().unwrap_or(&detail.id);
                        let file_str = detail.file.as_ref().map(|f| {
                            let path = std::path::Path::new(f);
                            path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone())
                        }).unwrap_or_default();
                        let loc_str = match (detail.start_line, detail.start_column) {
                            (Some(line), Some(col)) => format!("L{}:C{}", line + 1, col + 1),
                            (Some(line), _) => format!("L{}", line + 1),
                            _ => String::new(),
                        };
                        let func_name = detail.id.find("__").map(|pos| &detail.id[..pos]).unwrap_or(&detail.id);
                        let lang_tag = if func_name.starts_with("Java_") { "[C]" } else { "[J]" };
                        let text_info = if detail.text.is_empty() {
                            String::new()
                        } else {
                            let short_text = if detail.text.len() > 60 {
                                format!("{}...", &detail.text[..57])
                            } else {
                                detail.text.clone()
                            };
                            format!(" {}", short_text)
                        };
                        let file_prefix = if file_str.is_empty() { String::new() } else { format!("{}:", file_str) };
                        if loc_str.is_empty() {
                            println!("        {} {}{} {} [{}]{}", lang_tag, file_prefix, short_id, detail.kind, detail.kind, text_info);
                        } else {
                            println!("        {} {}{} @ {} [{}]{}", lang_tag, file_prefix, short_id, loc_str, detail.kind, text_info);
                        }
                    }
                }
            }
        }
        println!();
    }

    println!("=== Step 9: Path feasibility analysis ===");
    println!();
    println!("  Analyzing whether each path is feasible given branch conditions.");
    println!("  The C dispatchCommand now has a guard: arg<=0 goes to fibonacci,");
    println!("  arg>0 goes to square/cube/factorial. This creates clear");
    println!("  feasible and infeasible paths.");
    println!();

    let feasibility_queries: Vec<(&str, &str, &str)> = vec![
        ("dispatchCommand", "strcmp", "all_paths"),
        ("processWithFallback", "strcmp", "shortest"),
    ];

    for (from, to, strategy) in &feasibility_queries {
        println!("  Feasibility query: {} --{}--> {} [{}]", from, strategy, to, strategy);
        let results = analyze_paths_feasibility(&blackboard, from, to, strategy);

        if results.is_empty() {
            println!("    No paths found");
        } else {
            println!("    Found {} path(s):", results.len());
            for (i, result) in results.iter().enumerate() {
                if i >= 5 { break; }
                println!();
                println!("    Path {} — {}:", i + 1, result.status);

                if !result.branch_decisions.is_empty() {
                    println!("      Branch decisions:");
                    for (j, d) in result.branch_decisions.iter().enumerate() {
                        let file_str = d.source_file.as_ref().map(|f| {
                            let p = std::path::Path::new(f);
                            p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone())
                        }).unwrap_or_default();
                        let line_str = d.source_line.map(|l| format!("L{}", l + 1)).unwrap_or_default();
                        let loc = if file_str.is_empty() {
                            String::new()
                        } else if line_str.is_empty() {
                            format!("{}: ", file_str)
                        } else {
                            format!("{}:{}: ", file_str, line_str)
                        };
                        let branch_marker = match d.branch_taken {
                            BranchSide::True => "✓ TRUE",
                            BranchSide::False => "✗ FALSE",
                        };
                        println!("        [{}] {}if ({}) → {}", j, loc, d.condition_text, branch_marker);
                    }
                }

                if !result.constraints.is_empty() {
                    println!("      Path constraints:");
                    for (j, c) in result.constraints.iter().enumerate() {
                        println!("        [{}] {} {} {}  (from decision {})", j, c.variable, c.op, c.value, c.origin_decision);
                    }
                }

                if !result.variable_assignments.is_empty() {
                    println!("      Feasible solution:");
                    for a in &result.variable_assignments {
                        let type_str = a.type_hint.as_ref().map(|t| format!(":{}", t)).unwrap_or_default();
                        println!("        {}{} = {}  (from {})", a.variable, type_str, a.value, a.source);
                    }
                }

                if !result.conflicts.is_empty() {
                    println!("      Conflicts:");
                    for c in &result.conflicts {
                        println!("        constraint[{}] vs constraint[{}]: {}",
                            c.constraint_a, c.constraint_b, c.reason);
                    }
                }
            }
        }
        println!();
    }

    println!("  Cross-language feasibility (main -> strcmp):");
    println!("  Demonstrating branch decisions across Java and C boundaries.");
    println!();
    {
        let cross_results = analyze_paths_feasibility(&blackboard, "main", "strcmp", "all_paths");
        for (i, result) in cross_results.iter().enumerate() {
            if i >= 3 { break; }
            println!("    Cross-language path {} — {}:", i + 1, result.status);
            if !result.branch_decisions.is_empty() {
                for (j, d) in result.branch_decisions.iter().enumerate() {
                    let file_str = d.source_file.as_ref().map(|f| {
                        let p = std::path::Path::new(f);
                        p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone())
                    }).unwrap_or_default();
                    let line_str = d.source_line.map(|l| format!("L{}", l + 1)).unwrap_or_default();
                    let loc = if file_str.is_empty() { String::new() } else { format!("{}:{}: ", file_str, line_str) };
                    let branch_marker = match d.branch_taken {
                        BranchSide::True => "✓ TRUE",
                        BranchSide::False => "✗ FALSE",
                    };
                    println!("      [{}] {}if ({}) → {}", j, loc, d.condition_text, branch_marker);
                }
            }
            if !result.constraints.is_empty() {
                println!("    Constraints: {}",
                    result.constraints.iter()
                        .map(|c| format!("{}{}{}", c.variable, c.op, c.value))
                        .collect::<Vec<_>>()
                        .join(", "));
            }
            if !result.conflicts.is_empty() {
                println!("    Conflicts: {}",
                    result.conflicts.iter()
                        .map(|c| c.reason.clone())
                        .collect::<Vec<_>>()
                        .join("; "));
            }
            println!();
        }
    }

    println!("=== ALL STEPS COMPLETED ===");
    println!("CFG path demo: {} nodes, {} edges", total_nodes, total_edges);
}
