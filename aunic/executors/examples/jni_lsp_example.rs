use std::sync::Arc;
use std::thread;
use std::collections::HashMap;

use aunic::{
    GlobalBlackboard, Relation, init_logger,
    ExecutionDag, LspServer, GrpcServer, Orchestrator,
    ToolDescriptor, ToolType, WorkerManager, NotificationSender,
};
use aunic_executors::load_executors_from_toml;
use tokio::sync::{mpsc, broadcast};
use lsp_types::MessageType;

/// A single hover entry showing a data-flow relationship.
struct HoverEntry {
    relation: String,
    from_name: String,
    from_type: String,
    to_name: String,
    to_type: String,
    from_file: String,
    from_line: i32,
}

/// Pre-computed hover index: (file_path, line) → list of (col_start, col_end, entries).
/// Built once after analysis; queried by cursor position on every hover.
struct HoverIndex {
    /// (file_path, line) → Vec<(col_start, col_end, Vec<HoverEntry>)>
    map: HashMap<(String, u32), Vec<(u32, u32, Vec<HoverEntry>)>>,
}

impl HoverIndex {
    fn new() -> Self {
        Self { map: HashMap::new() }
    }

    /// Insert entries for a given file/line/column-range.
    fn insert(&mut self, file: &str, line: u32, col_start: u32, col_end: u32, entries: Vec<HoverEntry>) {
        if entries.is_empty() {
            return;
        }
        let key = (file.to_string(), line);
        self.map.entry(key).or_insert_with(Vec::new).push((col_start, col_end, entries));
    }

    /// Look up hover entries for a cursor position.
    /// Returns the combined entries from all matching column ranges.
    fn lookup(&self, file: &str, line: u32, col: u32) -> Vec<&HoverEntry> {
        let key = (file.to_string(), line);
        if let Some(ranges) = self.map.get(&key) {
            let mut result = Vec::new();
            for (cs, ce, entries) in ranges {
                if *cs <= col && col <= *ce {
                    result.extend(entries.iter());
                }
            }
            result
        } else {
            Vec::new()
        }
    }
}

/// Build the hover index from the graph.
/// This scans all edges once and maps node positions to hover entries.
fn build_hover_index(graph: &aunic::graph::Graph) -> HoverIndex {
    let mut index = HoverIndex::new();

    // First pass: build a map from instruction/basic_block node IDs to their
    // parent method's source file. Instruction nodes don't carry the `source`
    // attribute, so we infer it from the containing method via `contains` edges.
    let mut node_file_cache: HashMap<aunic::graph::NodeId, String> = HashMap::new();
    for edge in graph.all_edges() {
        if edge.relation.as_str() != "contains" {
            continue;
        }
        // from = method/cfg_entry/basic_block, to = instruction/basic_block
        if let Some(parent) = graph.get_node(edge.from) {
            let parent_type = parent.node_type.as_str();
            if parent_type == "method" || parent_type == "function" {
                if let Some(source) = parent.attributes.get("source") {
                    node_file_cache.insert(edge.to, source.clone());
                    // Also cache the method itself
                    node_file_cache.insert(edge.from, source.clone());
                }
            } else if parent_type == "cfg_entry" || parent_type == "basic_block" {
                // Propagate file from cfg_entry/basic_block to instructions
                if let Some(source) = node_file_cache.get(&edge.from) {
                    node_file_cache.insert(edge.to, source.clone());
                }
            }
        }
    }
    // Second pass: propagate from cfg_entry to basic_blocks and instructions
    for edge in graph.all_edges() {
        if edge.relation.as_str() != "contains" {
            continue;
        }
        if let Some(source) = node_file_cache.get(&edge.from).cloned() {
            node_file_cache.entry(edge.to).or_insert(source);
        }
    }

    let relevant_relations = [
        "calls", "jni_bridge", "data_flow", "flow_to", "points_to",
        "parameter_to", "argument_to", "returns_to", "alias",
        "field_access", "references",
    ];

    for edge in graph.all_edges() {
        let rel = edge.relation.as_str();
        if !relevant_relations.contains(&rel) {
            continue;
        }

        let from_node = match graph.get_node(edge.from) {
            Some(n) => n,
            None => continue,
        };
        let to_node = match graph.get_node(edge.to) {
            Some(n) => n,
            None => continue,
        };

        let entry = HoverEntry {
            relation: rel.to_string(),
            from_name: from_node.name.clone(),
            from_type: from_node.node_type.as_str().to_string(),
            to_name: to_node.name.clone(),
            to_type: to_node.node_type.as_str().to_string(),
            from_file: from_node.attributes.get("source").cloned().unwrap_or_default(),
            from_line: from_node.attributes.get("start_line")
                .and_then(|l| l.parse::<i32>().ok())
                .unwrap_or(-1),
        };

        // Determine the file and line for the "from" node.
        let (file, line, col_start, col_end) = extract_node_position_with_cache(&from_node, &node_file_cache);
        if !file.is_empty() && line < u32::MAX {
            index.insert(&file, line, col_start, col_end, vec![entry]);
        }

        // Also insert at the "to" node's position (so hovering on the target shows the source).
        let (file2, line2, col_start2, col_end2) = extract_node_position_with_cache(&to_node, &node_file_cache);
        if !file2.is_empty() && line2 < u32::MAX {
            let entry2 = HoverEntry {
                relation: rel.to_string(),
                from_name: from_node.name.clone(),
                from_type: from_node.node_type.as_str().to_string(),
                to_name: to_node.name.clone(),
                to_type: to_node.node_type.as_str().to_string(),
                from_file: from_node.attributes.get("source").cloned().unwrap_or_default(),
                from_line: from_node.attributes.get("start_line")
                    .and_then(|l| l.parse::<i32>().ok())
                    .unwrap_or(-1),
            };
            index.insert(&file2, line2, col_start2, col_end2, vec![entry2]);
        }
    }

    log::info!(target: "jni_lsp_example", "Hover index built: {} file/line entries", index.map.len());
    index
}

/// Extract (file, line, col_start, col_end) from a node's attributes.
/// Uses the node_file_cache to infer file path for instruction nodes.
/// Returns (empty_string, u32::MAX, 0, 0) if no position info available.
fn extract_node_position_with_cache(node: &aunic::graph::Node, file_cache: &HashMap<aunic::graph::NodeId, String>) -> (String, u32, u32, u32) {
    // Try node's own source attribute first, then fall back to cache
    let file = node.attributes.get("source").cloned()
        .or_else(|| file_cache.get(&node.id).cloned())
        .unwrap_or_default();
    if file.is_empty() {
        return (String::new(), u32::MAX, 0, 0);
    }

    let line = node.attributes.get("start_line")
        .and_then(|l| l.parse::<u32>().ok())
        .unwrap_or(u32::MAX);
    if line == u32::MAX {
        return (String::new(), u32::MAX, 0, 0);
    }
    // Convert 1-indexed (from parsers) to 0-indexed (LSP convention)
    let line = line.saturating_sub(1);

    let col_start = node.attributes.get("start_column")
        .and_then(|c| c.parse::<u32>().ok())
        .unwrap_or(0);
    let col_end = node.attributes.get("end_column")
        .and_then(|c| c.parse::<u32>().ok())
        .unwrap_or(u32::MAX);

    (file, line, col_start, col_end)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let analyze_only = args.iter().any(|a| a == "--analyze-only");

    // In stdio mode, logs must NOT go to stdout/stderr — only to a log file
    let log_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("jni_lsp_example")
        .join("logs")
        .join("jni_lsp_example.log");
    init_logger(false, Some(log_path));

    log::info!(target: "jni_lsp_example", "Starting JNI LSP server (analyze_only={})...", analyze_only);

    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let project_root = manifest_dir.parent().and_then(|p| p.parent()).unwrap_or(&manifest_dir);
    unsafe { std::env::set_var("AUNI_PROJECT_ROOT", project_root); }
    let config_path = manifest_dir.join("examples").join("jni_lsp_example").join("jni_lsp.toml");

    // === Set up shared GlobalBlackboard + gRPC server + Orchestrator ===

    let blackboard = Arc::new(GlobalBlackboard::new());

    // Create gRPC event channel
    let (event_tx, event_rx) = mpsc::channel(64);
    let (outbound_tx, _) = broadcast::channel(64);

    // Find available port for gRPC server
    let grpc_port = find_available_port(50070, 50080);

    // Start gRPC server in background thread
    let grpc_server = GrpcServer::new(grpc_port, event_tx);
    let _grpc_thread = thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            if let Err(e) = grpc_server.serve().await {
                log::error!(target: "jni_lsp_example::grpc", "gRPC server error: {}", e);
            }
        });
    });

    // Wait for gRPC server to start
    thread::sleep(std::time::Duration::from_millis(500));
    log::info!(target: "jni_lsp_example", "gRPC server started on port {}", grpc_port);

    // Build Orchestrator with shared blackboard
    let bb_for_orch = blackboard.clone();
    let worker_manager = WorkerManager::new(grpc_port);
    let orchestrator = Orchestrator::new_with_blackboard(
        worker_manager,
        event_rx,
        bb_for_orch,
        outbound_tx.clone(),
    );

    // === Run DAG analysis using Orchestrator ===

    let (mut registry, task_configs, _cache_config) = load_executors_from_toml(&config_path)
        .expect("Failed to load executor config");

    // Set the gRPC port on all executors so they pass --grpc-port=XXXX to external tools
    registry.set_grpc_port_all(grpc_port);

    let _dag = ExecutionDag::build(&registry).expect("Failed to build DAG");

    // Use run_dag_with_orchestrator: runs executors in DAG order while
    // draining gRPC events (GraphFragment) into the shared blackboard
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (orchestrator, outputs) = rt.block_on(async {
        orchestrator.run_dag_with_orchestrator(&mut registry, task_configs)
            .await
            .expect("DAG execution failed")
    });

    let total_nodes: usize = outputs.iter().map(|o| o.nodes_added).sum();
    let total_edges: usize = outputs.iter().map(|o| o.edges_added).sum();

    log::info!(target: "jni_lsp_example", "DAG complete: +{} nodes, +{} edges", total_nodes, total_edges);

    // Log jni_bridge edges
    let graph = blackboard.graph();
    let jni_bridge_edges = graph.find_edges_by_relation(Relation::jni_bridge());
    log::info!(target: "jni_lsp_example", "JNI bridge edges: {}", jni_bridge_edges.len());
    for edge in &jni_bridge_edges {
        let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
        let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
        log::info!(target: "jni_lsp_example", "  {} --jni_bridge--> {}", from_name, to_name);
    }

    // === --analyze-only mode: print results and exit ===
    if analyze_only {
        let graph = blackboard.graph();
        let mut out = String::new();
        out.push_str("=== JNI LSP Analysis Results ===\n");
        out.push_str(&format!("gRPC port: {}\n", grpc_port));
        out.push_str(&format!("Total: +{} nodes, +{} edges\n", total_nodes, total_edges));
        out.push_str(&format!("Graph: {} nodes, {} edges\n", graph.node_count(), graph.edge_count()));
        out.push_str(&format!("JNI bridge edges: {}\n", jni_bridge_edges.len()));
        for edge in &jni_bridge_edges {
            let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
            let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
            out.push_str(&format!("  {} --jni_bridge--> {}\n", from_name, to_name));
        }

        // Print all nodes
        out.push_str("\nAll nodes:\n");
        for node in graph.all_nodes() {
            out.push_str(&format!("  [{}] {} (source: {})\n",
                node.node_type.as_str(),
                node.name,
                node.attributes.get("source").unwrap_or(&"(unknown)".to_string())
            ));
        }

        // Print all edges
        out.push_str("\nAll edges:\n");
        for edge in graph.all_edges() {
            let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
            let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
            out.push_str(&format!("  {} --{}--> {}\n", from_name, edge.relation.as_str(), to_name));
        }

        // Write to both stdout and a result file
        print!("{}", out);
        let result_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join("jni_lsp_example")
            .join("analysis_result.txt");
        let _ = std::fs::write(&result_path, &out);

        // Also build hover index to verify position info (debug)
        let debug_index = build_hover_index(&graph);
        let mut debug_out = String::from("\n=== Hover Index (debug) ===\n");
        debug_out.push_str(&format!("Total file/line entries: {}\n", debug_index.map.len()));
        for ((file, line), ranges) in &debug_index.map {
            let short_file = file.rsplit('/').next().unwrap_or(file);
            for (cs, ce, entries) in ranges {
                for e in entries {
                    debug_out.push_str(&format!("  {}:{} col[{}-{}] [{}] {} --{}--> [{}] {}\n",
                        short_file, line, cs, ce, e.from_type, e.from_name, e.relation, e.to_type, e.to_name));
                }
            }
        }
        print!("{}", debug_out);
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .open(&result_path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, debug_out.as_bytes()));

        // Drop orchestrator (its run() event loop is not started, so just drop)
        drop(orchestrator);
        return;
    }

    // === LSP mode: start LSP server with hover handler ===

    // Keep the Orchestrator event loop running in background for LSP mode
    let _orch_thread = thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(orchestrator.run());
    });

    // Pre-compute the hover index once. This scans all edges and maps
    // (file, line, col_range) → hover entries, so LSP hover is a simple lookup.
    let graph_for_index = blackboard.graph();
    let hover_index = build_hover_index(&graph_for_index);
    let hover_index = Arc::new(hover_index);

    let bb2 = blackboard.clone();
    let bb_log = blackboard.clone();
    let project_dir = manifest_dir.join("examples").join("jni_lsp_example");

    LspServer::new()
        .register_tool(ToolDescriptor::new("jni_lsp", env!("CARGO_PKG_VERSION"), ToolType::Inline))
        .on_start(move |sender: NotificationSender| {
            let graph = bb_log.graph();
            let (node_count, edge_count) = (graph.node_count(), graph.edge_count());
            let jni_count = graph.find_edges_by_relation(Relation::jni_bridge()).len();
            let _ = sender.log_message(
                &format!("JNI LSP ready: {} nodes, {} edges, {} jni_bridge edges", node_count, edge_count, jni_count),
                MessageType::INFO,
            );
        })
        .on_hover(move |uri, position, _documents| {
            // Only handle files within the project directory
            let uri_path = uri.trim_start_matches("file://");
            if !uri_path.starts_with(project_dir.to_str().unwrap_or("")) {
                return Some(format!("⚠️ Not in JNI LSP project directory.\nProject: {}", project_dir.display()));
            }

            // Direct lookup in pre-computed index — no string search needed.
            let entries = hover_index.lookup(uri_path, position.line, position.character);

            if entries.is_empty() {
                return None;
            }

            let mut lines = Vec::new();
            for entry in entries {
                let loc = if entry.from_line >= 0 && !entry.from_file.is_empty() {
                    format!(" ({}:{})", entry.from_file, entry.from_line)
                } else if !entry.from_file.is_empty() {
                    format!(" ({})", entry.from_file)
                } else {
                    String::new()
                };
                lines.push(format!("[{}] {} --{}--> [{}] {}{}",
                    entry.from_type, entry.from_name, entry.relation,
                    entry.to_type, entry.to_name, loc));
            }
            Some(lines.join("\n"))
        })
        .on_action("listJniBridges", move |_params, _ctx| {
            let graph = bb2.graph();
            let jni_bridge_rel = Relation::jni_bridge();
            let jni_edges = graph.find_edges_by_relation(jni_bridge_rel);
            let bridges: Vec<serde_json::Value> = jni_edges.iter().map(|edge| {
                let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
                let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
                serde_json::json!({
                    "from": from_name,
                    "to": to_name,
                    "relation": "jni_bridge"
                })
            }).collect();
            Some(serde_json::json!({ "bridges": bridges }))
        })
        .on_action("listWorkers", |_params, _ctx| {
            Some(serde_json::json!({
                "workers": []
            }))
        })
        .run();

    log::info!(target: "jni_lsp_example", "Shutting down...");
}

fn find_available_port(start: u16, end: u16) -> u16 {
    for port in start..=end {
        if std::net::TcpListener::bind(format!("127.0.0.1:{}", port)).is_ok() {
            return port;
        }
    }
    panic!("No available port found in range {}-{}", start, end);
}
