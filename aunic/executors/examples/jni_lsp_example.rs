use std::sync::Arc;
use std::thread;
use std::collections::HashMap;

use aunic::{
    GlobalBlackboard, Relation, init_logger,
    ExecutionDag, LspServer, GrpcServer, Orchestrator,
    ToolDescriptor, ToolType, WorkerManager, NotificationSender, CommMonitor,
    executor::ExecutorOutput,
};
use aunic_executors::load_executors_from_toml;
use tokio::sync::{mpsc, broadcast};
use lsp_types::MessageType;

/// A single hover entry showing a data-flow relationship.
#[derive(Clone)]
struct HoverEntry {
    relation: String,
    from_name: String,
    from_type: String,
    to_name: String,
    to_type: String,
    from_file: String,
    from_line: i32,
}

/// A symbol name span: covers only the identifier name (e.g., "add" in
/// "public int add(int a, int b)"), not the entire method body.
/// Used by LSP hover to trigger only when the cursor is on the name itself.
/// The span may span multiple lines (though typically just one).
#[derive(Clone)]
struct NameSpan {
    start_line: u32,
    start_col: u32,
    end_line: u32,
    end_col: u32,
}

impl NameSpan {
    /// Check if a cursor position falls within this span.
    fn contains(&self, line: u32, col: u32) -> bool {
        if line < self.start_line || line > self.end_line {
            return false;
        }
        if line == self.start_line && col < self.start_col {
            return false;
        }
        if line == self.end_line && col > self.end_col {
            return false;
        }
        true
    }
}

/// Pre-computed hover index: (file_path) → list of (name_span, entries).
/// Built once after analysis; queried by cursor position on every hover.
/// Uses symbol name spans so hover only triggers on the identifier name,
/// not anywhere on the method/function declaration line.
struct HoverIndex {
    /// file_path → Vec<(NameSpan, Vec<HoverEntry>)>
    map: HashMap<String, Vec<(NameSpan, Vec<HoverEntry>)>>,
}

impl HoverIndex {
    fn new() -> Self {
        Self { map: HashMap::new() }
    }

    /// Insert entries for a given file and name span.
    fn insert(&mut self, file: &str, span: NameSpan, entries: Vec<HoverEntry>) {
        if entries.is_empty() {
            return;
        }
        self.map.entry(file.to_string()).or_insert_with(Vec::new).push((span, entries));
    }

    /// Look up hover entries for a cursor position.
    /// Returns the combined entries from all matching name spans, deduplicated.
    fn lookup(&self, file: &str, line: u32, col: u32) -> Vec<&HoverEntry> {
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if let Some(spans) = self.map.get(file) {
            for (span, entries) in spans {
                if span.contains(line, col) {
                    for entry in entries {
                        let key = format!("{}|{}|{}|{}|{}",
                            entry.from_type, entry.from_name, entry.relation,
                            entry.to_type, entry.to_name);
                        if !seen.contains(&key) {
                            seen.insert(key);
                            result.push(entry);
                        }
                    }
                }
            }
        }
        result
    }

    /// Debug: list all entries for a file (any line), for diagnostic logging.
    fn list_file_entries(&self, file: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(spans) = self.map.get(file) {
            for (span, entries) in spans {
                for e in entries {
                    out.push(format!("  span L{}:{}-L{}:{} [{}] {} --{}--> [{}] {}",
                        span.start_line, span.start_col, span.end_line, span.end_col,
                        e.from_type, e.from_name, e.relation, e.to_type, e.to_name));
                }
            }
        }
        out
    }

    /// Debug: print the entire hover index to log.
    fn log_full_index(&self) {
        log::info!(target: "jni_lsp_example", "=== HOVER INDEX FULL DUMP ===");
        log::info!(target: "jni_lsp_example", "Total files: {}", self.map.len());
        for (file, spans) in &self.map {
            log::info!(target: "jni_lsp_example", "File: {}", file);
            for (span, entries) in spans {
                log::info!(target: "jni_lsp_example", "  Span: L{}:{}-L{}:{} ({} entries)",
                    span.start_line, span.start_col, span.end_line, span.end_col, entries.len());
                for e in entries {
                    log::info!(target: "jni_lsp_example", "    Entry: [{}] {} --{}--> [{}] {} (from_file={}, from_line={})",
                        e.from_type, e.from_name, e.relation, e.to_type, e.to_name, e.from_file, e.from_line);
                }
            }
        }
        log::info!(target: "jni_lsp_example", "=== END HOVER INDEX DUMP ===");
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

    // Third pass: propagate file from instructions to variables via defined_at edges.
    // Variable nodes don't have a direct `source` attribute; they get their file
    // from the instruction that defines them.
    for edge in graph.all_edges() {
        if edge.relation.as_str() != "defined_at" {
            continue;
        }
        // from = variable, to = defining instruction
        if let Some(source) = node_file_cache.get(&edge.to).cloned() {
            node_file_cache.entry(edge.from).or_insert(source);
        }
    }

    let relevant_relations = [
        "calls", "jni_bridge", "data_flow", "flow_to", "points_to",
        "parameter_to", "argument_to", "returns_to", "alias",
        "field_access", "references", "use", "defined_at", "assigns", "bridge",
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

        // Insert at the "from" node's name span position.
        if let Some((file, span)) = extract_name_span(&from_node, &node_file_cache) {
            index.insert(&file, span, vec![entry.clone()]);
        }

        // Also insert at the "to" node's position (so hovering on the target shows the source).
        if let Some((file2, span2)) = extract_name_span(&to_node, &node_file_cache) {
            index.insert(&file2, span2, vec![entry]);
        }
    }

    log::info!(target: "jni_lsp_example", "Hover index built: {} file entries", index.map.len());
    index
}

/// Extract the symbol name span from a node's attributes.
///
/// # Name span sources
///
/// ## Java nodes (JavaCfgWorker.java)
/// - **Method nodes**: Have `name_start_line`, `name_start_column`,
///   `name_end_line`, `name_end_column` extracted from
///   `method.getName().getRange()`. This covers only the method name
///   identifier (e.g., "add" in "public int add(int a, int b)"), not the
///   entire method signature or body. All values are 0-indexed.
/// - **Instruction nodes**: Use `start_line`/`start_column`/`end_column`
///   from the enclosing AST node's range. These represent the instruction's
///   position (e.g., a call expression), not a symbol name. The instruction
///   ID format is `methodSignature__iN_kind`.
/// - **Parameter nodes**: Have `name_start_line`, `name_start_column`,
///   `name_end_line`, `name_end_column` extracted from parameter range.
/// - **Variable nodes**: Have `start_line`, `start_column`, `end_line`,
///   `end_column` covering the variable name identifier.
///
/// ## C nodes (clang_worker.cpp)
/// - **Function nodes**: Have `name_start_line`, `name_start_column`,
///   `name_end_line`, `name_end_column` extracted from
///   `clang_getSpellingLocation`. The end column is computed as
///   `start_column + name.length()` since clang doesn't provide the spelling
///   end position directly.
/// - **Instruction nodes**: Same as Java — use `start_line`/`start_column`/
///   `end_column` when available.
/// - **Parameter nodes**: No position info currently — need to add.
///
/// ## Missing position info
/// - `basic_block`, `cfg_entry` nodes: No name span attributes.
///   Not indexed for hover.
///
/// Returns None if the node has no usable name span.
fn extract_name_span(node: &aunic::graph::Node, file_cache: &HashMap<aunic::graph::NodeId, String>) -> Option<(String, NameSpan)> {
    // Try node's own `source` attribute first (method/function/variable nodes have it).
    // For instruction/basic_block nodes, fall back to the file_cache which is
    // built by walking `contains` edges from parent methods.
    let file = node.attributes.get("source").cloned()
        .or_else(|| file_cache.get(&node.id).cloned())?;
    if file.is_empty() {
        return None;
    }

    // Priority 1: name_start_line/name_start_column (symbol name span).
    // This is set by Java method nodes, C function nodes, and Java parameter nodes.
    if let Some(name_start_line) = node.attributes.get("name_start_line") {
        let start_line = name_start_line.parse::<u32>().ok()?;
        let start_col = node.attributes.get("name_start_column")
            .and_then(|c| c.parse::<u32>().ok())
            .unwrap_or(0);
        let end_line = node.attributes.get("name_end_line")
            .and_then(|l| l.parse::<u32>().ok())
            .unwrap_or(start_line);
        let end_col = node.attributes.get("name_end_column")
            .and_then(|c| c.parse::<u32>().ok())
            .unwrap_or(u32::MAX);
        return Some((file, NameSpan { start_line, start_col, end_line, end_col }));
    }

    // Priority 2: start_line/start_column/end_column (variable nodes and instruction nodes).
    // Variable nodes use this for their name span (e.g., "sum" in "int sum = ...").
    // Instruction nodes use this for their instruction span (e.g., "sum = add(10, 20)").
    let start_line = node.attributes.get("start_line")
        .and_then(|l| l.parse::<u32>().ok())?;
    // NOTE: start_line is already 0-indexed. Both the Java analyzer
    // (JavaCfgWorker.java:285,165-166: `range.begin.line - 1`) and the C
    // analyzer (clang_worker.cpp:150-153: `instr.start.line -= 1`) convert
    // from the frontend's 1-indexed lines to 0-indexed before storing.
    let start_col = node.attributes.get("start_column")
        .and_then(|c| c.parse::<u32>().ok())
        .unwrap_or(0);
    let end_line = node.attributes.get("end_line")
        .and_then(|l| l.parse::<u32>().ok())
        .unwrap_or(start_line);
    let end_col = node.attributes.get("end_column")
        .and_then(|c| c.parse::<u32>().ok())
        .unwrap_or(u32::MAX);

    Some((file, NameSpan { start_line, start_col, end_line, end_col }))
}

/// Produce a short, human-readable name for a graph node.
///
/// Node names follow these conventions:
/// - Method/function: `com.example.Class.method(params):ret` → `method`
/// - Instruction:     `com.example.Class.method(params):ret__iN_kind` → `method.iN_kind`
/// - Basic block:     `com.example.Class.method(params):ret__BBN_label` → `method.BBN_label`
/// - CFG entry:       `com.example.Class.method(params):ret__cfg_entry` → `method.cfg_entry`
/// - Parameter:       `com.example.Class.method(params):ret#N:type` → `method#N`
/// - Unknown:         `println(?)` → `println`
///
/// The short name strips the package/class qualifier and the return type,
/// keeping only the method name and any suffix that distinguishes the node
/// within that method (instruction index, basic block label, parameter index).
fn short_node_name(full: &str) -> String {
    full.to_string()
}

fn main() {
    log::info!(target: "jni_lsp_example", "[STEP 001] Starting main function");
    
    let args: Vec<String> = std::env::args().collect();
    log::info!(target: "jni_lsp_example", "[STEP 002] Args: {:?}", args);
    
    let analyze_only = args.iter().any(|a| a == "--analyze-only");
    log::info!(target: "jni_lsp_example", "[STEP 003] analyze_only={}", analyze_only);

    // In stdio mode, logs must NOT go to stdout/stderr — only to a log file
    let log_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("jni_lsp_example")
        .join("logs")
        .join("jni_lsp_example.log");
    log::info!(target: "jni_lsp_example", "[STEP 004] Initializing logger with path: {}", log_path.display());
    init_logger(false, Some(log_path));

    log::info!(target: "jni_lsp_example", "[STEP 005] Logger initialized successfully");
    log::info!(target: "jni_lsp_example", "[STEP 006] Starting JNI LSP server (analyze_only={})...", analyze_only);

    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    log::info!(target: "jni_lsp_example", "[STEP 007] manifest_dir: {}", manifest_dir.display());
    
    let project_root = manifest_dir.parent().and_then(|p| p.parent()).unwrap_or(&manifest_dir);
    log::info!(target: "jni_lsp_example", "[STEP 008] project_root: {}", project_root.display());
    
    unsafe { std::env::set_var("AUNI_PROJECT_ROOT", project_root); }
    log::info!(target: "jni_lsp_example", "[STEP 009] AUNI_PROJECT_ROOT set");
    
    let config_path = manifest_dir.join("examples").join("jni_lsp_example").join("jni_lsp.toml");
    log::info!(target: "jni_lsp_example", "[STEP 010] config_path: {}", config_path.display());

    // === Set up shared GlobalBlackboard + gRPC server + Orchestrator ===

    log::info!(target: "jni_lsp_example", "[STEP 011] Creating GlobalBlackboard...");
    let blackboard = Arc::new(GlobalBlackboard::new());
    log::info!(target: "jni_lsp_example", "[STEP 012] GlobalBlackboard created");

    // Create communication monitor for logging gRPC and LSP messages
    let log_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("jni_lsp_example")
        .join("logs");
    log::info!(target: "jni_lsp_example", "[STEP 013] Creating CommMonitor with log_dir: {}", log_dir.display());
    let monitor = Arc::new(CommMonitor::new(&log_dir));
    log::info!(target: "jni_lsp_example", "[STEP 014] CommMonitor created");

    // Create gRPC event channel
    log::info!(target: "jni_lsp_example", "[STEP 015] Creating gRPC event channel...");
    let (event_tx, event_rx) = mpsc::channel(64);
    let (outbound_tx, _) = broadcast::channel(64);
    log::info!(target: "jni_lsp_example", "[STEP 016] gRPC event channel created");

    // Find available port for gRPC server
    log::info!(target: "jni_lsp_example", "[STEP 017] Finding available port...");
    let grpc_port = find_available_port(50070, 50080);
    log::info!(target: "jni_lsp_example", "[STEP 018] Found available port: {}", grpc_port);

    // Start gRPC server in background thread with comm monitor
    log::info!(target: "jni_lsp_example", "[STEP 019] Creating GrpcServer...");
    let grpc_server = GrpcServer::new(grpc_port, event_tx).with_monitor(monitor.clone());
    log::info!(target: "jni_lsp_example", "[STEP 020] GrpcServer created, starting in background thread...");
    
    let _grpc_thread = thread::spawn(move || {
        log::info!(target: "jni_lsp_example::grpc_thread", "[GRPC THREAD] Starting gRPC server thread...");
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            log::info!(target: "jni_lsp_example::grpc_thread", "[GRPC THREAD] Calling grpc_server.serve()...");
            if let Err(e) = grpc_server.serve().await {
                log::error!(target: "jni_lsp_example::grpc", "[GRPC THREAD] gRPC server error: {}", e);
            }
            log::info!(target: "jni_lsp_example::grpc_thread", "[GRPC THREAD] gRPC server serve() returned");
        });
        log::info!(target: "jni_lsp_example::grpc_thread", "[GRPC THREAD] Thread exiting");
    });

    // Wait for gRPC server to start
    log::info!(target: "jni_lsp_example", "[STEP 021] Waiting 500ms for gRPC server to start...");
    thread::sleep(std::time::Duration::from_millis(500));
    log::info!(target: "jni_lsp_example", "[STEP 022] gRPC server started on port {}", grpc_port);

    // Build Orchestrator with shared blackboard and comm monitor
    log::info!(target: "jni_lsp_example", "[STEP 023] Building Orchestrator...");
    let bb_for_orch = blackboard.clone();
    let worker_manager = WorkerManager::new(grpc_port);
    let orchestrator = Orchestrator::new_with_blackboard(
        worker_manager,
        event_rx,
        bb_for_orch,
        outbound_tx.clone(),
    ).with_monitor(monitor.clone());
    log::info!(target: "jni_lsp_example", "[STEP 024] Orchestrator created");

    // === Run DAG analysis using Orchestrator ===

    log::info!(target: "jni_lsp_example", "[STEP 025] Loading executors from TOML...");
    let (mut registry, task_configs, _cache_config) = load_executors_from_toml(&config_path)
        .expect("Failed to load executor config");
    log::info!(target: "jni_lsp_example", "[STEP 026] Executors loaded: {} executors, {} task configs", 
        registry.names().len(), task_configs.len());

    // Set the gRPC port on all executors so they pass --grpc-port=XXXX to external tools
    log::info!(target: "jni_lsp_example", "[STEP 027] Setting gRPC port {} on all executors...", grpc_port);
    registry.set_grpc_port_all(grpc_port);
    log::info!(target: "jni_lsp_example", "[STEP 028] gRPC port set");

    log::info!(target: "jni_lsp_example", "[STEP 029] Building ExecutionDAG...");
    let _dag = ExecutionDag::build(&registry).expect("Failed to build DAG");
    log::info!(target: "jni_lsp_example", "[STEP 030] ExecutionDAG built");

    // Use run_dag_with_orchestrator_hooked: runs executors in DAG order while
    // draining gRPC events (GraphFragment) into the shared blackboard. After
    // each task completes, the hook logs the current graph state.
    log::info!(target: "jni_lsp_example", "[STEP 031] Creating tokio runtime for DAG execution...");
    let rt = tokio::runtime::Runtime::new().unwrap();
    log::info!(target: "jni_lsp_example", "[STEP 032] Tokio runtime created, starting DAG execution...");
    
    let (orchestrator, outputs) = rt.block_on(async {
        log::info!(target: "jni_lsp_example::dag", "[DAG] Starting run_dag_with_orchestrator_hooked...");
        let result = orchestrator.run_dag_with_orchestrator_hooked(
            &mut registry,
            task_configs,
            Some(|task_id: &str, output: &ExecutorOutput, graph: &aunic::graph::Graph| {
                log::info!(
                    target: "jni_lsp_example",
                    "[TASK DONE] {} → +{} nodes, +{} edges | graph total: {} nodes, {} edges",
                    task_id, output.nodes_added, output.edges_added,
                    graph.node_count(), graph.edge_count()
                );
            }),
        )
            .await;
        log::info!(target: "jni_lsp_example::dag", "[DAG] run_dag_with_orchestrator_hooked returned");
        result.expect("DAG execution failed")
    });
    log::info!(target: "jni_lsp_example", "[STEP 033] DAG execution completed");

    let total_nodes: usize = outputs.iter().map(|o| o.nodes_added).sum();
    let total_edges: usize = outputs.iter().map(|o| o.edges_added).sum();

    log::info!(target: "jni_lsp_example", "[STEP 034] DAG complete: +{} nodes, +{} edges", total_nodes, total_edges);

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
    log::info!(target: "jni_lsp_example", "[STEP 035] Checking analyze_only mode: {}", analyze_only);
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

        // Print all nodes (with position attributes for debugging)
        // Build a file cache: propagate `source` from method/function nodes
        // to their contained basic_block/instruction/cfg_entry children via
        // `contains` edges, and to variables/heap_objects via `defined_at`/
        // `assigns`/`bridge`/`points_to` edges. Iterates until fixpoint to
        // handle arbitrary-depth containment chains.
        let mut node_file_cache: HashMap<aunic::graph::NodeId, String> = HashMap::new();
        // Seed: method/function nodes with a `source` attribute.
        for node in graph.all_nodes() {
            let ntype = node.node_type.as_str();
            if (ntype == "method" || ntype == "function") {
                if let Some(source) = node.attributes.get("source") {
                    node_file_cache.insert(node.id, source.clone());
                }
            }
        }
        // Iterate: propagate source along `contains`, `defined_at`,
        // `assigns`, `bridge`, `points_to`, and `returns_to` edges in
        // both directions until no new entries are added.
        let propagating_relations = [
            "contains", "defined_at", "assigns", "bridge", "points_to", "returns_to",
        ];
        loop {
            let mut changed = false;
            for edge in graph.all_edges() {
                let rel = edge.relation.as_str();
                if !propagating_relations.contains(&rel) { continue; }
                // Propagate in both directions.
                if let Some(s) = node_file_cache.get(&edge.from).cloned() {
                    if !node_file_cache.contains_key(&edge.to) {
                        node_file_cache.insert(edge.to, s);
                        changed = true;
                    }
                }
                if let Some(s) = node_file_cache.get(&edge.to).cloned() {
                    if !node_file_cache.contains_key(&edge.from) {
                        node_file_cache.insert(edge.from, s);
                        changed = true;
                    }
                }
            }
            if !changed { break; }
        }

        out.push_str("\nAll nodes:\n");
        for node in graph.all_nodes() {
            // Source: own attribute (if non-empty), or inherited from parent
            // via file cache, or "(unknown)".
            let source = node.attributes.get("source")
                .filter(|s| !s.is_empty())
                .cloned()
                .or_else(|| node_file_cache.get(&node.id).cloned())
                .unwrap_or_else(|| "(unknown)".to_string());
            let dash = "-".to_string();

            // Full span: start_line:start_col - end_line:end_col
            let span = match node.attributes.get("start_line") {
                Some(sl) => {
                    let sc = node.attributes.get("start_column").unwrap_or(&dash);
                    let el = node.attributes.get("end_line").unwrap_or(sl);
                    let ec = node.attributes.get("end_column").unwrap_or(&dash);
                    format!("span:L{}:{}-L{}:{}", sl, sc, el, ec)
                }
                None => "span:-".to_string(),
            };
            // Name span: name_start_line:name_start_col - name_end_line:name_end_col
            let namespan = match node.attributes.get("name_start_line") {
                Some(nl) => {
                    let nsc = node.attributes.get("name_start_column").unwrap_or(&dash);
                    let nel = node.attributes.get("name_end_line").unwrap_or(nl);
                    let nec = node.attributes.get("name_end_column").unwrap_or(&dash);
                    format!("namespan:L{}:{}-L{}:{}", nl, nsc, nel, nec)
                }
                None => "namespan:-".to_string(),
            };

            let ntype = node.node_type.as_str();
            // For function/method: span (full body) and namespan (identifier)
            // are distinct — show both. For variables/parameters, the span
            // already covers just the name, so showing both is redundant —
            // show only span. For basic_block/cfg_entry: neither is available.
            let pos_info = if ntype == "function" || ntype == "method" {
                format!("{}, {}", span, namespan)
            } else {
                span
            };

            out.push_str(&format!("  [{}] {} (source: {}, {})\n",
                ntype, node.name, source, pos_info
            ));
        }

        // Print all edges
        out.push_str("\nAll edges:\n");
        for edge in graph.all_edges() {
            let from = graph.get_node(edge.from);
            let to = graph.get_node(edge.to);
            let from_label = from.map(|n| format!("[{}] {}", n.node_type.as_str(), short_node_name(&n.name))).unwrap_or_default();
            let to_label = to.map(|n| format!("[{}] {}", n.node_type.as_str(), short_node_name(&n.name))).unwrap_or_default();
            out.push_str(&format!("  {} --{}--> {}\n", from_label, edge.relation.as_str(), to_label));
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
        debug_out.push_str(&format!("Total file entries: {}\n", debug_index.map.len()));
        for (file, spans) in &debug_index.map {
            let short_file = file.rsplit('/').next().unwrap_or(file);
            for (span, entries) in spans {
                for e in entries {
                    debug_out.push_str(&format!("  {} L{}:{}-L{}:{} [{}] {} --{}--> [{}] {}\n",
                        short_file, span.start_line, span.start_col, span.end_line, span.end_col,
                        e.from_type, e.from_name, e.relation, e.to_type, e.to_name));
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
        
        // Log some LSP messages for testing purposes in analyze-only mode
        log::info!(target: "jni_lsp_example", "Logging test LSP messages...");
        monitor.log_lsp_request("initialize", &serde_json::json!({
            "processId": 12345,
            "rootUri": "file:///home/zhangchi/auni/auni_pixi/aunic/executors/examples/jni_lsp_example",
            "capabilities": {}
        }));
        monitor.log_lsp_response("initialize", &serde_json::json!({
            "capabilities": {
                "hoverProvider": true,
                "executeCommandProvider": {
                    "commands": ["listJniBridges", "listWorkers"]
                }
            }
        }));
        monitor.log_lsp_notification("textDocument/didOpen", &serde_json::json!({
            "textDocument": {
                "uri": "file:///home/zhangchi/auni/auni_pixi/aunic/executors/examples/jni_lsp_example/java-src/com/example/jni/NativeCalculator.java",
                "languageId": "java",
                "version": 1,
                "text": "public class NativeCalculator { ... }"
            }
        }));
        
        return;
    }

    // === LSP mode: start LSP server with hover handler ===
    log::info!(target: "jni_lsp_example", "[STEP 036] Entering LSP mode");

    // Keep the Orchestrator event loop running in background for LSP mode
    log::info!(target: "jni_lsp_example", "[STEP 037] Starting orchestrator event loop in background thread...");
    let _orch_thread = thread::spawn(move || {
        log::info!(target: "jni_lsp_example::orch_thread", "[ORCH THREAD] Starting orchestrator thread...");
        let rt = tokio::runtime::Runtime::new().unwrap();
        log::info!(target: "jni_lsp_example::orch_thread", "[ORCH THREAD] Calling orchestrator.run()...");
        rt.block_on(orchestrator.run());
        log::info!(target: "jni_lsp_example::orch_thread", "[ORCH THREAD] orchestrator.run() returned, thread exiting");
    });
    log::info!(target: "jni_lsp_example", "[STEP 038] Orchestrator thread started");

    // Build hover index on demand per request, since gRPC fragments may arrive
    // asynchronously after DAG execution completes. The graph is small, so rebuilding
    // is fast and ensures we always have the latest nodes.
    log::info!(target: "jni_lsp_example", "[STEP 039] Preparing LSP Server setup...");
    
    let bb_log_start = blackboard.clone();
    let bb_log_hover = blackboard.clone();
    let project_dir = manifest_dir.join("examples").join("jni_lsp_example");

    log::info!(target: "jni_lsp_example", "[STEP 040] Creating LspServer with monitor...");
    let server = LspServer::new()
        .with_monitor(monitor.clone())
        .register_tool(ToolDescriptor::new("jni_lsp", env!("CARGO_PKG_VERSION"), ToolType::Inline))
        .on_start(move |sender: NotificationSender| {
            log::info!(target: "jni_lsp_example::on_start", "[ON_START] on_start handler called");
            let graph = bb_log_start.graph();
            let (node_count, edge_count) = (graph.node_count(), graph.edge_count());
            let jni_count = graph.find_edges_by_relation(Relation::jni_bridge()).len();
            log::info!(target: "jni_lsp_example::on_start", "[ON_START] Sending log message: {} nodes, {} edges, {} jni_bridge edges", 
                node_count, edge_count, jni_count);
            let _ = sender.log_message(
                &format!("JNI LSP ready: {} nodes, {} edges, {} jni_bridge edges", node_count, edge_count, jni_count),
                MessageType::INFO,
            );
            log::info!(target: "jni_lsp_example::on_start", "[ON_START] log_message sent");
        })
        .on_hover(move |uri, position, _documents| {
            // Only handle files within the project directory
            let uri_path = uri.trim_start_matches("file://");

            log::info!(target: "jni_lsp_example",
                "HOVER REQUEST: uri={}, line={}, character={}",
                uri, position.line, position.character);
            log::info!(target: "jni_lsp_example",
                "HOVER uri_path (stripped): {}", uri_path);

            if !uri_path.starts_with(project_dir.to_str().unwrap_or("")) {
                log::info!(target: "jni_lsp_example",
                    "HOVER: file not in project dir {}, returning warning", project_dir.display());
                return Some(format!("⚠️ Not in JNI LSP project directory.\nProject: {}", project_dir.display()));
            }

            // Build the hover index on each request from the latest graph
            // state. The orchestrator's background event loop may have added
            // nodes/edges since the last request (e.g., delayed gRPC fragments
            // from external workers), so a stale pre-computed index would miss
            // entries. The graph is small, so rebuilding is fast.
            let graph = bb_log_hover.graph();
            let hover_index = build_hover_index(&graph);
            log::info!(target: "jni_lsp_example",
                "HOVER: index rebuilt: {} file entries, {} nodes, {} edges",
                hover_index.map.len(), graph.node_count(), graph.edge_count());

            // Log all index entries for this file for diagnosis
            match hover_index.map.get(uri_path) {
                None => {
                    log::info!(target: "jni_lsp_example",
                        "HOVER: no index entries for file={}", uri_path);
                }
                Some(spans) => {
                    log::info!(target: "jni_lsp_example",
                        "HOVER: found {} spans for file={}, line={}, col={}",
                        spans.len(), uri_path, position.line, position.character);
                    for (i, (span, entries)) in spans.iter().enumerate() {
                        let matches = span.contains(position.line, position.character);
                        log::info!(target: "jni_lsp_example",
                            "HOVER: span[{}] L{}:{}-L{}:{} → {} ({} entries)",
                            i, span.start_line, span.start_col, span.end_line, span.end_col,
                            if matches { "MATCH" } else { "no match" },
                            entries.len());
                        for e in entries {
                            log::info!(target: "jni_lsp_example",
                                "HOVER:   entry: [{}] {} --{}--> [{}] {} (from_file={}, from_line={})",
                                e.from_type, e.from_name, e.relation, e.to_type, e.to_name, e.from_file, e.from_line);
                        }
                    }
                }
            }

            // Direct lookup in freshly-built index.
            let entries = hover_index.lookup(uri_path, position.line, position.character);

            log::info!(target: "jni_lsp_example",
                "HOVER: lookup returned {} matching entries", entries.len());

            if entries.is_empty() {
                log::info!(target: "jni_lsp_example", "HOVER: no match, returning None");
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
                let line_str = format!("[{}] {} --{}--> [{}] {}{}",
                    entry.from_type, entry.from_name, entry.relation,
                    entry.to_type, entry.to_name, loc);
                log::info!(target: "jni_lsp_example", "HOVER: output line: {}", line_str);
                lines.push(line_str);
            }
            let result = lines.join("\n");
            log::info!(target: "jni_lsp_example", "HOVER: final result: {:?}", result);
            Some(result)
        })
        .on_action("listJniBridges", move |_params, _ctx| {
            let graph = blackboard.graph();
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
        });
    
    log::info!(target: "jni_lsp_example", "[STEP 041] LspServer configured, calling run()...");
    server.run();
    log::info!(target: "jni_lsp_example", "[STEP 042] LspServer.run() returned, shutting down...");
}

fn find_available_port(start: u16, end: u16) -> u16 {
    for port in start..=end {
        if std::net::TcpListener::bind(format!("127.0.0.1:{}", port)).is_ok() {
            return port;
        }
    }
    panic!("No available port found in range {}-{}", start, end);
}
