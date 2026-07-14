use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dashmap::DashMap;
use std::collections::HashMap;
use tokio::sync::{mpsc, oneshot, broadcast};

use crate::worker_manager::WorkerManager;
use crate::pb::OrchestrationMessage;
use crate::graph::{Graph, NodeId, Edge, Relation, Confidence, Provenance, NodeType, RichPath};
use crate::executor::{
    ExecutorRegistry, ExecutionDag, ExecutorOutput, ExecutorTaskConfig,
    TaskContext, EnvironmentConfig,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum TaskResult {
    Success(String),
    Error(String),
}

impl TaskResult {
    pub fn is_error(&self) -> bool {
        matches!(self, TaskResult::Error(_))
    }

    pub fn is_success(&self) -> bool {
        matches!(self, TaskResult::Success(_))
    }

    pub fn error_message(&self) -> Option<&str> {
        match self {
            TaskResult::Error(msg) => Some(msg),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            TaskResult::Success(msg) => Some(msg),
            TaskResult::Error(msg) => Some(msg),
        }
    }
}

impl std::fmt::Display for TaskResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TaskResult::Success(msg) => write!(f, "{}", msg),
            TaskResult::Error(msg) => write!(f, "Error: {}", msg),
        }
    }
}

pub enum OrchestrationEvent {
    WorkerConnected {
        worker_id: String,
        channel: mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>,
    },
    WorkerReady { worker_id: String },
    TaskCompleted { worker_id: String, trace_id: String, result: TaskResult },
    TaskYield { worker_id: String, trace_id: String, yield_reason: String },
    GraphFragmentReceived {
        worker_id: String,
        trace_id: String,
        nodes: Vec<FragmentNode>,
        edges: Vec<FragmentEdge>,
    },
    SubmitTask {
        worker_id: String,
        trace_id: String,
        interaction_type: String,
        parameters: std::collections::HashMap<String, String>,
        reply_to: oneshot::Sender<TaskResult>,
    },
    ResumeTask {
        worker_id: String,
        trace_id: String,
        target_function: String,
    },
    GraphQuery {
        query_type: GraphQueryType,
        reply_to: oneshot::Sender<GraphQueryResult>,
    },
    Shutdown,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FragmentNode {
    pub id: i64,
    pub node_type: String,
    pub attributes: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FragmentEdge {
    pub from: i64,
    pub to: i64,
    pub relation: String,
    pub confidence: String,
    pub attributes: HashMap<String, String>,
}

/// Lightweight node specification for internal tools.
/// Avoids the overhead of FragmentNode's String-based attributes when
/// the tool is in-process and can directly construct typed values.
#[derive(Debug, Clone)]
pub struct NodeSpec {
    pub name: String,
    pub node_type: NodeType,
    pub attributes: HashMap<String, String>,
    pub source_location: Option<crate::location::FilePosition>,
}

/// Lightweight edge specification for internal tools.
#[derive(Debug, Clone)]
pub struct EdgeSpec {
    pub from_name: String,
    pub to_name: String,
    pub relation: Relation,
    pub confidence: Confidence,
    pub provenance: Provenance,
    pub attributes: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub enum GraphQueryType {
    AllNodes,
    AllEdges,
    NodeById { id: NodeId },
    Successors { node_id: NodeId },
    Predecessors { node_id: NodeId },
    NodesByType { node_type: NodeType },
    NodeByName { name: String },
    EdgesByRelation { relation: String },
    ShortestPath { from_name: String, to_name: String },
    Stats,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum GraphQueryResult {
    Nodes { nodes: Vec<crate::graph::Node> },
    Edges { edges: Vec<Edge> },
    NodeIds { ids: Vec<NodeId> },
    ShortestPathResult { result: Option<RichPath> },
    Stats { node_count: usize, edge_count: usize },
    Empty,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum OutboundEvent {
    WorkerConnected { worker_id: String },
    WorkerDisconnected { worker_id: String },
    WorkerReady { worker_id: String },
    TaskStarted { worker_id: String, trace_id: String, interaction_type: String },
    TaskCompleted { worker_id: String, trace_id: String, result: TaskResult },
    TaskFailed { worker_id: String, trace_id: String, error: String },
    GraphFragmentReceived { worker_id: String, trace_id: String, node_count: usize, edge_count: usize },
    GraphUpdated { node_count: usize, edge_count: usize },
}

enum TaskState {
    WaitingForConnection {
        worker_id: String,
        reply_to: oneshot::Sender<TaskResult>,
        connection_notifier: oneshot::Sender<()>,
        interaction_type: String,
        parameters: std::collections::HashMap<String, String>,
    },
    WaitingForResponse {
        worker_id: String,
        reply_to: oneshot::Sender<TaskResult>,
    },
    Yielded {
        worker_id: String,
        reply_to: oneshot::Sender<TaskResult>,
        yield_reason: String,
        context: String,
    },
    Failed {
        worker_id: String,
        reply_to: oneshot::Sender<TaskResult>,
        error: String,
        context: String,
    },
}

impl TaskState {
    fn is_waiting_for_connection(&self) -> bool {
        matches!(self, TaskState::WaitingForConnection { .. })
    }

    fn state_name(&self) -> &'static str {
        match self {
            TaskState::WaitingForConnection { .. } => "waiting_for_connection",
            TaskState::WaitingForResponse { .. } => "waiting_for_response",
            TaskState::Yielded { .. } => "yielded",
            TaskState::Failed { .. } => "failed",
        }
    }
}

pub struct GlobalBlackboard {
    data: DashMap<String, String>,
    graph: Graph,
    node_name_to_id: DashMap<String, NodeId>,
    semantic_key_to_id: DashMap<String, NodeId>,
    next_local_offset: AtomicU64,
    merge_strategy_registry: crate::merge_strategy::MergeStrategyRegistry,
    cache: Option<crate::cache::GraphCache>,
}

impl GlobalBlackboard {
    pub fn new() -> Self {
        Self {
            data: DashMap::new(),
            graph: Graph::new(),
            node_name_to_id: DashMap::new(),
            semantic_key_to_id: DashMap::new(),
            next_local_offset: AtomicU64::new(1),
            merge_strategy_registry: crate::merge_strategy::MergeStrategyRegistry::new(),
            cache: None,
        }
    }

    /// Create a GlobalBlackboard with cache enabled.
    /// Does NOT auto-load the full graph; task-level incremental loading is done per-task in run_dag.
    pub fn with_cache(cache: crate::cache::GraphCache) -> Self {
        let mut bb = Self {
            data: DashMap::new(),
            graph: Graph::new(),
            node_name_to_id: DashMap::new(),
            semantic_key_to_id: DashMap::new(),
            next_local_offset: AtomicU64::new(1),
            merge_strategy_registry: crate::merge_strategy::MergeStrategyRegistry::new(),
            cache: None,
        };
        bb.cache = Some(cache);
        bb
    }

    pub fn register_merge_strategy(&self, strategy: std::sync::Arc<dyn crate::merge_strategy::NodeMergeStrategy>) {
        self.merge_strategy_registry.register(strategy);
    }

    /// Enable cache on an existing blackboard.
    /// Does NOT auto-load the full graph; task-level incremental loading is done per-task in run_dag.
    pub fn enable_cache(&mut self, cache: crate::cache::GraphCache) -> Result<(), String> {
        self.cache = Some(cache);
        Ok(())
    }

    /// Check if caching is enabled.
    pub fn has_cache(&self) -> bool {
        self.cache.is_some()
    }

    /// Get a reference to the cache, if enabled.
    pub fn cache(&self) -> Option<&crate::cache::GraphCache> {
        self.cache.as_ref()
    }

    /// Persist the current graph to cache.
    pub fn persist_to_cache(&self) -> Result<(), String> {
        if let Some(ref cache) = self.cache {
            cache.save_graph(&self.graph)?;
        }
        Ok(())
    }

    pub fn set(&self, key: String, value: String) {
        self.data.insert(key, value);
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.data.get(key).map(|v| v.clone())
    }

    pub fn merge_fragment(
        &self,
        trace_id: &str,
        fragment_nodes: Vec<FragmentNode>,
        fragment_edges: Vec<FragmentEdge>,
        merge_strategy_name: Option<&str>,
    ) -> (usize, usize) {
        let _timer = crate::perf::ScopeTimer::new(format!(
            "merge_fragment({} nodes, {} edges)",
            fragment_nodes.len(), fragment_edges.len()
        ));
        let mut nodes_added = 0usize;
        let mut edges_added = 0usize;

        let strategy = merge_strategy_name
            .and_then(|name| self.merge_strategy_registry.get(name))
            .unwrap_or_else(|| self.merge_strategy_registry.get_default());
        log::info!(target: "aunic::orchestrator", "[merge_fragment] Using merge strategy '{}' for trace {}", strategy.name(), trace_id);

        let offset = self.next_local_offset.fetch_add(1000000, Ordering::SeqCst);
        log::info!(target: "aunic::orchestrator", "[merge_fragment] Assigned offset {} for trace {}", offset, trace_id);

        let mut id_remap: HashMap<i64, String> = HashMap::new();

        for fnode in &fragment_nodes {
            let adjusted_id = format!("{}", fnode.id + offset as i64);
            id_remap.insert(fnode.id, adjusted_id.clone());

            if let Some(semantic_key) = strategy.semantic_key(&fnode.node_type, &fnode.attributes) {
                if let Some(existing_node_id) = self.semantic_key_to_id.get(&semantic_key).map(|r| *r) {
                    log::debug!(target: "aunic::orchestrator", "[merge_fragment] Semantic match: {} -> existing node {}", semantic_key, existing_node_id.0);
                    id_remap.insert(fnode.id, self.graph.get_node(existing_node_id).map(|n| n.name).unwrap_or(adjusted_id.clone()));

                    if let Some(mut node) = self.graph.get_node(existing_node_id) {
                        strategy.merge(&mut node, fnode);
                        self.graph.update_node(node);
                    }
                    continue;
                }
            }

            if let Some(existing_id) = self.node_name_to_id.get(&adjusted_id).map(|r| *r) {
                if let Some(mut node) = self.graph.get_node(existing_id) {
                    strategy.merge(&mut node, fnode);
                    self.graph.update_node(node);
                }

                if let Some(semantic_key) = strategy.semantic_key(&fnode.node_type, &fnode.attributes) {
                    self.semantic_key_to_id.insert(semantic_key, existing_id);
                }
            } else {
                let node_name = fnode.attributes.get("name").cloned().unwrap_or_else(|| adjusted_id.clone());
                let node_id = self.graph.create_node(
                    NodeType::new(&fnode.node_type),
                    node_name,
                );
                if let Some(mut node) = self.graph.get_node(node_id) {
                    if let Some(loc) = Self::extract_location_from_attrs(&fnode.attributes) {
                        node.source_location = Some(loc);
                    }
                    for (k, v) in &fnode.attributes {
                        node.attributes.insert(k.clone(), v.clone());
                    }
                    node.attributes.remove("name");
                    self.graph.update_node(node);
                }
                self.node_name_to_id.insert(adjusted_id.clone(), node_id);

                if let Some(semantic_key) = strategy.semantic_key(&fnode.node_type, &fnode.attributes) {
                    self.semantic_key_to_id.insert(semantic_key, node_id);
                }
                nodes_added += 1;
            }
        }

        for fedge in &fragment_edges {
            let inferred_to_type = if fedge.relation == "calls" { "function" } else { "unknown" };
            let inferred_from_type = if fedge.relation == "calls" { "function" } else { "unknown" };

            let from_adjusted = id_remap.get(&fedge.from).cloned().unwrap_or_else(|| {
                format!("{}", fedge.from + offset as i64)
            });

            let to_adjusted = id_remap.get(&fedge.to).cloned().unwrap_or_else(|| {
                format!("{}", fedge.to + offset as i64)
            });

            let from_id = if self.node_name_to_id.contains_key(&from_adjusted) {
                *self.node_name_to_id.get(&from_adjusted).unwrap()
            } else if let Some(existing_id) = self.find_node_id_by_prefix(&format!("{}(", from_adjusted)) {
                self.node_name_to_id.insert(from_adjusted.clone(), existing_id);
                existing_id
            } else {
                let new_id = self.graph.create_node(NodeType::new(inferred_from_type), from_adjusted.clone());
                self.node_name_to_id.insert(from_adjusted.clone(), new_id);
                new_id
            };

            let to_id = if self.node_name_to_id.contains_key(&to_adjusted) {
                *self.node_name_to_id.get(&to_adjusted).unwrap()
            } else if let Some(existing_id) = self.find_node_id_by_prefix(&format!("{}(", to_adjusted)) {
                self.node_name_to_id.insert(to_adjusted.clone(), existing_id);
                existing_id
            } else {
                let new_id = self.graph.create_node(NodeType::new(inferred_to_type), to_adjusted.clone());
                self.node_name_to_id.insert(to_adjusted.clone(), new_id);
                new_id
            };

            let relation = parse_relation(&fedge.relation);
            let confidence = parse_confidence(&fedge.confidence);
            let provenance = Provenance::new(
                fedge.attributes.get("tool").cloned().unwrap_or_default(),
                fedge.attributes.get("tool_version").cloned().unwrap_or_default(),
                trace_id,
            );

            if self.graph.has_edge_with_relation(from_id, to_id, &relation) {
                continue;
            }

            let mut edge_attrs: HashMap<String, String> = fedge.attributes.clone();
            edge_attrs.remove("tool");
            edge_attrs.remove("tool_version");

            self.graph.create_edge_with_attributes(from_id, to_id, relation, confidence, provenance, edge_attrs);
            edges_added += 1;
        }

        (nodes_added, edges_added)
    }

    /// Merge a batch of node/edge specs directly into the graph.
    /// Used by internal tools that don't need the Fragment serialization layer.
    /// Skips the String→typed parsing overhead of merge_fragment.
    pub fn merge_batch(
        &self,
        node_specs: Vec<NodeSpec>,
        edge_specs: Vec<EdgeSpec>,
    ) -> (usize, usize) {
        let _timer = crate::perf::ScopeTimer::new(format!(
            "merge_batch({} nodes, {} edges)",
            node_specs.len(), edge_specs.len()
        ));
        let mut nodes_added = 0usize;
        let mut edges_added = 0usize;

        for spec in &node_specs {
            if let Some(existing_id) = self.node_name_to_id.get(&spec.name) {
                let existing_id = *existing_id;
                if let Some(mut node) = self.graph.get_node(existing_id) {
                    if node.node_type.as_str() == "unknown" && spec.node_type.as_str() != "unknown" {
                        node.node_type = spec.node_type.clone();
                    }
                    if let Some(ref loc) = spec.source_location {
                        node.source_location = Some(loc.clone());
                    }
                    for (k, v) in &spec.attributes {
                        node.attributes.insert(k.clone(), v.clone());
                    }
                    self.graph.update_node(node);
                }
            } else {
                let node_id = if let Some(ref loc) = spec.source_location {
                    self.graph.create_node_with_location(
                        spec.node_type.clone(),
                        spec.name.clone(),
                        loc.clone(),
                    )
                } else {
                    self.graph.create_node(
                        spec.node_type.clone(),
                        spec.name.clone(),
                    )
                };
                if let Some(mut node) = self.graph.get_node(node_id) {
                    for (k, v) in &spec.attributes {
                        node.attributes.insert(k.clone(), v.clone());
                    }
                    self.graph.update_node(node);
                }
                self.node_name_to_id.insert(spec.name.clone(), node_id);
                nodes_added += 1;
            }
        }

        for spec in &edge_specs {
            let from_id = if let Some(id) = self.node_name_to_id.get(&spec.from_name) {
                *id.value()
            } else if let Some(existing_id) = self.find_node_id_by_prefix(&format!("{}(", spec.from_name)) {
                self.node_name_to_id.insert(spec.from_name.clone(), existing_id);
                existing_id
            } else {
                let new_id = self.graph.create_node(NodeType::new("unknown"), spec.from_name.clone());
                self.node_name_to_id.insert(spec.from_name.clone(), new_id);
                new_id
            };

            let to_id = if let Some(id) = self.node_name_to_id.get(&spec.to_name) {
                *id.value()
            } else if let Some(existing_id) = self.find_node_id_by_prefix(&format!("{}(", spec.to_name)) {
                self.node_name_to_id.insert(spec.to_name.clone(), existing_id);
                existing_id
            } else {
                let new_id = self.graph.create_node(NodeType::new("unknown"), spec.to_name.clone());
                self.node_name_to_id.insert(spec.to_name.clone(), new_id);
                new_id
            };

            // Skip duplicate edges (same from→to+relation)
            if self.graph.has_edge_with_relation(from_id, to_id, &spec.relation) {
                continue;
            }

            self.graph.create_edge_with_attributes(
                from_id, to_id,
                spec.relation.clone(),
                spec.confidence,
                spec.provenance.clone(),
                spec.attributes.clone(),
            );
            edges_added += 1;
        }

        (nodes_added, edges_added)
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn node_name_to_id(&self, name: &str) -> Option<NodeId> {
        self.node_name_to_id.get(name).map(|r| *r)
    }

    pub fn node_name_iter(&self) -> dashmap::iter::Iter<String, NodeId> {
        self.node_name_to_id.iter()
    }

    pub fn find_nodes_by_prefix(&self, prefix: &str) -> Vec<(String, NodeId)> {
        self.node_name_to_id.iter()
            .filter(|entry| entry.key().starts_with(prefix))
            .map(|entry| (entry.key().clone(), *entry.value()))
            .collect()
    }

    pub fn find_node_id_by_prefix(&self, prefix: &str) -> Option<NodeId> {
        let mut best: Option<(NodeId, usize)> = None;
        for entry in self.node_name_to_id.iter() {
            if entry.key().starts_with(prefix) {
                let paren_end = entry.key().find(')').map(|i| i + 1).unwrap_or(0);
                let is_method_or_function = self.graph.get_node(*entry.value())
                    .map(|n| n.node_type.as_str() == "method" || n.node_type.as_str() == "function")
                    .unwrap_or(false);
                let priority = if is_method_or_function && paren_end > 0 {
                    2
                } else if is_method_or_function {
                    1
                } else {
                    0
                };
                match best {
                    None => best = Some((*entry.value(), priority)),
                    Some((_, bp)) if priority > bp => best = Some((*entry.value(), priority)),
                    _ => {}
                }
            }
        }
        best.map(|(id, _)| id)
    }

    pub fn graph_stats(&self) -> (usize, usize) {
        (self.graph.node_count(), self.graph.edge_count())
    }

    fn extract_location_from_attrs(attrs: &std::collections::HashMap<String, String>) -> Option<crate::location::FilePosition> {
        let start_line = attrs.get("start_line")?.parse::<u32>().ok()?;
        let start_column = attrs.get("start_column")?.parse::<u32>().ok()?;
        let start_offset = attrs.get("start_offset")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let end_line = attrs.get("end_line")?.parse::<u32>().ok()?;
        let end_column = attrs.get("end_column")?.parse::<u32>().ok()?;
        let end_offset = attrs.get("end_offset")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);

        Some(crate::location::FilePosition {
            file_id: crate::location::FileId(0),
            range: crate::location::TextRange {
                start: crate::location::TextPosition {
                    line: start_line,
                    column: start_column,
                    offset: start_offset,
                },
                end: crate::location::TextPosition {
                    line: end_line,
                    column: end_column,
                    offset: end_offset,
                },
            },
        })
    }
}

fn parse_relation(s: &str) -> Relation {
    Relation::from_name(s)
}

fn parse_confidence(s: &str) -> Confidence {
    match s {
        "accurate" => Confidence::Accurate,
        "must" => Confidence::Must,
        "may" => Confidence::May,
        "must_not" => Confidence::MustNot,
        "probably" => Confidence::Probably,
        _ => Confidence::May,
    }
}

pub struct Orchestrator {
    event_rx: mpsc::Receiver<OrchestrationEvent>,
    blackboard: Arc<GlobalBlackboard>,
    worker_manager: Arc<tokio::sync::Mutex<WorkerManager>>,
    worker_channels: DashMap<String, mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>>,
    tasks: DashMap<String, TaskState>,
    pending_tasks_by_worker: DashMap<String, Vec<String>>,
    outbound_tx: broadcast::Sender<OutboundEvent>,
    monitor: Option<Arc<crate::comm_monitor::CommMonitor>>,
}

impl Orchestrator {
    pub fn new(worker_manager: WorkerManager, event_rx: mpsc::Receiver<OrchestrationEvent>, outbound_tx: broadcast::Sender<OutboundEvent>) -> Self {
        Self {
            event_rx,
            blackboard: Arc::new(GlobalBlackboard::new()),
            worker_manager: Arc::new(tokio::sync::Mutex::new(worker_manager)),
            worker_channels: DashMap::new(),
            tasks: DashMap::new(),
            pending_tasks_by_worker: DashMap::new(),
            outbound_tx,
            monitor: None,
        }
    }

    pub fn new_shared(worker_manager: Arc<tokio::sync::Mutex<WorkerManager>>, event_rx: mpsc::Receiver<OrchestrationEvent>, outbound_tx: broadcast::Sender<OutboundEvent>) -> Self {
        Self {
            event_rx,
            blackboard: Arc::new(GlobalBlackboard::new()),
            worker_manager,
            worker_channels: DashMap::new(),
            tasks: DashMap::new(),
            pending_tasks_by_worker: DashMap::new(),
            outbound_tx,
            monitor: None,
        }
    }

    pub fn new_with_blackboard(worker_manager: WorkerManager, event_rx: mpsc::Receiver<OrchestrationEvent>, blackboard: Arc<GlobalBlackboard>, outbound_tx: broadcast::Sender<OutboundEvent>) -> Self {
        Self {
            event_rx,
            blackboard,
            worker_manager: Arc::new(tokio::sync::Mutex::new(worker_manager)),
            worker_channels: DashMap::new(),
            tasks: DashMap::new(),
            pending_tasks_by_worker: DashMap::new(),
            outbound_tx,
            monitor: None,
        }
    }

    pub fn with_monitor(mut self, monitor: Arc<crate::comm_monitor::CommMonitor>) -> Self {
        self.monitor = Some(monitor);
        self
    }

    pub fn blackboard(&self) -> Arc<GlobalBlackboard> {
        self.blackboard.clone()
    }

    pub async fn run(mut self) {
        log::info!(target: "aunic::orchestrator", "[ORCHESTRATOR] Starting event loop");
        while let Some(event) = self.event_rx.recv().await {
            if matches!(event, OrchestrationEvent::Shutdown) {
                log::info!(target: "aunic::orchestrator", "[ORCHESTRATOR] Shutdown requested");
                break;
            }
            self.handle_event(event).await;
        }
    }

    fn task_state_transition(&self, trace_id: &str, from_state: Option<&'static str>, to_state: &'static str, reason: &str) {
        match from_state {
            Some(from) => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] {} -> {} ({})", trace_id, from, to_state, reason);
            }
            None => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] (none) -> {} ({})", trace_id, to_state, reason);
            }
        }
    }

    fn task_removed(&self, trace_id: &str, reason: &str) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] removed ({})", trace_id, reason);
    }

    async fn handle_submit_task(
        &self,
        worker_id: &str,
        trace_id: &str,
        interaction_type: &str,
        parameters: &std::collections::HashMap<String, String>,
        reply_to: oneshot::Sender<TaskResult>,
    ) {
        let (worker_alive, interaction_config) = {
            let mut manager = self.worker_manager.lock().await;
            let alive = manager.is_worker_alive(worker_id);
            let config = manager.get_interaction(worker_id, interaction_type).cloned();
            (alive, config)
        };

        if interaction_config.is_none() {
            self.task_state_transition(trace_id, None, "failed", "interaction not found");
            self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                worker_id: worker_id.to_string(),
                reply_to,
                error: format!("Interaction '{}' not found", interaction_type),
                context: format!("worker_id={}, trace_id={}", worker_id, trace_id),
            });
            return;
        }

        if !worker_alive {
            let mut manager = self.worker_manager.lock().await;
            match manager.spawn_worker_if_needed(worker_id) {
                Ok(_) => {}
                Err(e) => {
                    self.task_state_transition(trace_id, None, "failed", "worker spawn failed");
                    self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                        worker_id: worker_id.to_string(),
                        reply_to,
                        error: format!("Failed to spawn worker: {}", e),
                        context: format!("worker_id={}, trace_id={}", worker_id, trace_id),
                    });
                    return;
                }
            }
        }

        if let Some(channel) = self.worker_channels.get(worker_id) {
            self.send_task_to_channel(worker_id, trace_id, interaction_type, parameters, reply_to, &channel).await;
        } else {
            let (connection_notifier, connection_rx) = oneshot::channel();

            self.task_state_transition(trace_id, None, "waiting_for_connection", "worker channel not ready");
            self.tasks.insert(trace_id.to_string(), TaskState::WaitingForConnection {
                worker_id: worker_id.to_string(),
                reply_to,
                connection_notifier,
                interaction_type: interaction_type.to_string(),
                parameters: parameters.clone(),
            });

            self.pending_tasks_by_worker
                .entry(worker_id.to_string())
                .or_insert_with(Vec::new)
                .push(trace_id.to_string());

            let trace_id_clone = trace_id.to_string();
            tokio::spawn(async move {
                let _ = connection_rx.await;
                log::info!(target: "aunic::orchestrator", "[TASK:{}] Connection notified for pending task", trace_id_clone);
            });
        }
    }

    async fn send_task_to_channel(
        &self,
        worker_id: &str,
        trace_id: &str,
        interaction_type: &str,
        parameters: &std::collections::HashMap<String, String>,
        reply_to: oneshot::Sender<TaskResult>,
        channel: &mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>,
    ) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] sending to worker {} (interaction: {}, params: {:?})", trace_id, worker_id, interaction_type, parameters);

        let msg = OrchestrationMessage {
            trace_id: trace_id.to_string(),
            payload: Some(crate::pb::orchestration_message::Payload::StartTask(crate::pb::StartTaskCommand {
                interaction_type: interaction_type.to_string(),
                parameters: parameters.clone(),
            })),
        };

        if let Some(ref monitor) = self.monitor {
            monitor.log_orchestration_message(worker_id, &msg);
        }

        match channel.send(Ok(msg)).await {
            Ok(()) => {
                self.task_state_transition(trace_id, None, "waiting_for_response", "task sent to worker");
                self.tasks.insert(trace_id.to_string(), TaskState::WaitingForResponse {
                    worker_id: worker_id.to_string(),
                    reply_to,
                });
            }
            Err(e) => {
                self.task_state_transition(trace_id, None, "failed", "channel send failed");
                self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                    worker_id: worker_id.to_string(),
                    reply_to,
                    error: format!("Channel send failed: {}", e),
                    context: format!("worker_id={}, trace_id={}, interaction_type={}", worker_id, trace_id, interaction_type),
                });
            }
        }
    }

    async fn process_pending_tasks(&self, worker_id: &str) {
        let pending_trace_ids: Vec<String> = match self.pending_tasks_by_worker.remove(worker_id) {
            Some((_, trace_ids)) => trace_ids,
            None => return,
        };

        log::info!(target: "aunic::orchestrator", "[WORKER:{}] Processing {} pending tasks", worker_id, pending_trace_ids.len());

        if let Some(channel) = self.worker_channels.get(worker_id) {
            for trace_id in pending_trace_ids {
                let mut task_state = match self.tasks.get_mut(&trace_id) {
                    Some(state) => state,
                    None => continue,
                };

                if !task_state.is_waiting_for_connection() {
                    continue;
                }

                let (reply_to, connection_notifier, interaction_type, parameters) = match std::mem::replace(&mut *task_state, TaskState::Failed {
                    worker_id: worker_id.to_string(),
                    reply_to: oneshot::channel().0,
                    error: "state machine error".to_string(),
                    context: trace_id.clone(),
                }) {
                    TaskState::WaitingForConnection { worker_id: _, reply_to, connection_notifier, interaction_type, parameters } => (reply_to, connection_notifier, interaction_type, parameters),
                    _ => unreachable!(),
                };

                let msg = OrchestrationMessage {
                        trace_id: trace_id.clone(),
                        payload: Some(crate::pb::orchestration_message::Payload::StartTask(crate::pb::StartTaskCommand {
                            interaction_type: interaction_type.clone(),
                            parameters: parameters.clone(),
                        })),
                    };

                    if let Some(ref monitor) = self.monitor {
                        monitor.log_orchestration_message(worker_id, &msg);
                    }

                    match channel.send(Ok(msg)).await {
                    Ok(()) => {
                        let _ = connection_notifier.send(());
                        self.task_state_transition(&trace_id, Some("waiting_for_connection"), "waiting_for_response", "pending task sent");
                        *task_state = TaskState::WaitingForResponse {
                            worker_id: worker_id.to_string(),
                            reply_to,
                        };
                    }
                    Err(e) => {
                        self.task_state_transition(&trace_id, Some("waiting_for_connection"), "failed", "channel send failed");
                        *task_state = TaskState::Failed {
                            worker_id: worker_id.to_string(),
                            reply_to,
                            error: format!("Channel send failed: {}", e),
                            context: format!("worker_id={}, trace_id={}", worker_id, trace_id),
                        };
                    }
                }
            }
        }
    }

    async fn handle_task_completed(&self, trace_id: String, result: TaskResult) {
        self.blackboard.set(trace_id.clone(), format!("{:?}", result));

        if let Some((_, state)) = self.tasks.remove(&trace_id) {
            match state {
                TaskState::WaitingForResponse { worker_id: _, reply_to } => {
                    let _ = reply_to.send(result);
                }
                TaskState::Yielded { worker_id: _, reply_to, .. } => {
                    let _ = reply_to.send(result);
                }
                TaskState::WaitingForConnection { worker_id: _, reply_to, .. } => {
                    let _ = reply_to.send(TaskResult::Error("task completed while waiting for connection".to_string()));
                }
                TaskState::Failed { worker_id: _, reply_to, .. } => {
                    let _ = reply_to.send(TaskResult::Error("task already failed".to_string()));
                }
            }
            self.task_removed(&trace_id, "task completed");
        }
    }

    async fn handle_task_yield(&self, trace_id: String, yield_reason: String) {
        if let Some(mut state) = self.tasks.get_mut(&trace_id) {
            let (reply_to, context, worker_id) = match std::mem::replace(&mut *state, TaskState::Failed {
                worker_id: "unknown".to_string(),
                reply_to: oneshot::channel().0,
                error: "state machine error".to_string(),
                context: trace_id.clone(),
            }) {
                TaskState::WaitingForResponse { worker_id, reply_to } => (reply_to, self.blackboard.get(&trace_id).unwrap_or_default(), worker_id),
                TaskState::Yielded { worker_id, reply_to, yield_reason: _, context } => (reply_to, context, worker_id),
                _ => return,
            };

            self.blackboard.set(format!("{}_yield", trace_id), yield_reason.clone());

            *state = TaskState::Yielded {
                worker_id,
                reply_to,
                yield_reason: yield_reason.clone(),
                context: context.clone(),
            };
        }
    }

    async fn handle_resume_task(
        &self,
        worker_id: &str,
        trace_id: &str,
        target_function: &str,
    ) {
        if let Some(channel) = self.worker_channels.get(worker_id) {
            let msg = OrchestrationMessage {
                trace_id: trace_id.to_string(),
                payload: Some(crate::pb::orchestration_message::Payload::ResumeTask(crate::pb::ResumeTaskCommand {
                    target_function: target_function.to_string(),
                })),
            };

            match channel.send(Ok(msg)).await {
                Ok(()) => {
                    if let Some(mut state) = self.tasks.get_mut(trace_id) {
                        if let TaskState::Yielded { worker_id, reply_to, .. } = std::mem::replace(&mut *state, TaskState::Failed {
                            worker_id: worker_id.to_string(),
                            reply_to: oneshot::channel().0,
                            error: "state machine error".to_string(),
                            context: trace_id.to_string(),
                        }) {
                            *state = TaskState::WaitingForResponse { worker_id, reply_to };
                        }
                    }
                }
                Err(e) => {
                    log::error!(target: "aunic::orchestrator", "[TASK:{}] Failed to send resume: {}", trace_id, e);
                }
            }
        }
    }

    async fn handle_graph_query(
        &self,
        query_type: GraphQueryType,
        reply_to: oneshot::Sender<GraphQueryResult>,
    ) {
        let graph = self.blackboard.graph();
        let result = match query_type {
            GraphQueryType::AllNodes => {
                GraphQueryResult::Nodes { nodes: graph.all_nodes() }
            }
            GraphQueryType::AllEdges => {
                GraphQueryResult::Edges { edges: graph.all_edges() }
            }
            GraphQueryType::NodeById { id } => {
                match graph.get_node(id) {
                    Some(node) => GraphQueryResult::Nodes { nodes: vec![node] },
                    None => GraphQueryResult::Empty,
                }
            }
            GraphQueryType::Successors { node_id } => {
                GraphQueryResult::NodeIds { ids: graph.successors(node_id) }
            }
            GraphQueryType::Predecessors { node_id } => {
                GraphQueryResult::NodeIds { ids: graph.predecessors(node_id) }
            }
            GraphQueryType::NodesByType { node_type } => {
                GraphQueryResult::Nodes { nodes: graph.find_nodes_by_type(&node_type) }
            }
            GraphQueryType::NodeByName { name } => {
                match self.blackboard.node_name_to_id(&name) {
                    Some(id) => match graph.get_node(id) {
                        Some(node) => GraphQueryResult::Nodes { nodes: vec![node] },
                        None => GraphQueryResult::Empty,
                    },
                    None => GraphQueryResult::Empty,
                }
            }
            GraphQueryType::EdgesByRelation { relation } => {
                let rel = parse_relation(&relation);
                GraphQueryResult::Edges { edges: graph.find_edges_by_relation(rel) }
            }
            GraphQueryType::ShortestPath { from_name, to_name } => {
                let from_id = self.blackboard.node_name_to_id(&from_name);
                let to_id = self.blackboard.node_name_to_id(&to_name);
                let result = match (from_id, to_id) {
                    (Some(fid), Some(tid)) => graph.find_shortest_path(fid, tid),
                    _ => None,
                };
                GraphQueryResult::ShortestPathResult { result }
            }
            GraphQueryType::Stats => {
                GraphQueryResult::Stats {
                    node_count: graph.node_count(),
                    edge_count: graph.edge_count(),
                }
            }
        };

        let _ = reply_to.send(result);
    }

    /// Run DAG-based executor scheduling within the Orchestrator event loop.
    ///
    /// Unlike the standalone `run_dag`, this method integrates with the gRPC event loop:
    /// - Executors in gRPC mode launch external tools that connect back via gRPC
    /// - GraphFragment events from gRPC workers are merged into the shared blackboard
    /// - The event loop continues processing while executors run
    ///
    /// This solves the fundamental conflict between `run_dag` and `Orchestrator`:
    /// both share the same `GlobalBlackboard`, and gRPC fragments flow through
    /// the Orchestrator's event channel into that shared blackboard.
    pub async fn run_dag_with_orchestrator(
        mut self,
        registry: &mut ExecutorRegistry,
        task_configs: HashMap<String, Vec<ExecutorTaskConfig>>,
    ) -> Result<(Self, Vec<ExecutorOutput>), String> {
        // No-op hook: the type annotation is required so the compiler can
        // infer F for run_dag_with_orchestrator_hooked.
        let no_hook: Option<fn(&str, &ExecutorOutput, &Graph)> = None;
        self.run_dag_with_orchestrator_hooked(registry, task_configs, no_hook).await
    }

    /// Like `run_dag_with_orchestrator`, but invokes `hook` after each task
    /// completes. The hook receives the task's output and a snapshot of the
    /// current graph (via the shared blackboard), and may perform arbitrary
    /// side effects (logging, writing files, emitting notifications, etc.).
    ///
    /// The hook is called after the task's output has been recorded and gRPC
    /// events have been drained, so the graph snapshot reflects the task's
    /// contributions.
    pub async fn run_dag_with_orchestrator_hooked<F>(
        mut self,
        registry: &mut ExecutorRegistry,
        task_configs: HashMap<String, Vec<ExecutorTaskConfig>>,
        mut hook: Option<F>,
    ) -> Result<(Self, Vec<ExecutorOutput>), String>
    where
        F: FnMut(&str, &ExecutorOutput, &Graph),
    {
        let _timer = crate::perf::ScopeTimer::new("run_dag_with_orchestrator");
        let dag = ExecutionDag::build(registry)?;

        let mut all_outputs = Vec::new();
        let mut provenance_map: HashMap<String, Provenance> = HashMap::new();

        for (level_idx, level) in dag.execution_order().iter().enumerate() {
            log::info!(target: "auni::orchestrator", "[DAG] Level {}: {:?}", level_idx, level);
            for executor_name in level {
                log::info!(target: "auni::orchestrator", "[DAG] Processing executor: {}", executor_name);
                let executor = registry.get_mut(executor_name)
                    .ok_or_else(|| format!("Executor '{}' not found in registry", executor_name))?;

                let dep_names = dag.dependencies_of(executor_name);
                let dependency_provenances: Vec<Provenance> = dep_names
                    .iter()
                    .filter_map(|n| provenance_map.get(n).cloned())
                    .collect();

                let incremental = executor.descriptor().incremental;
                let executor_env = executor.descriptor().environment.clone();

                let tasks = task_configs.get(executor_name)
                    .cloned()
                    .unwrap_or_default();
                log::info!(target: "auni::orchestrator", "[DAG] Executor {} has {} tasks", executor_name, tasks.len());

                if tasks.is_empty() {
                    let resolved = executor_env.overlay(&EnvironmentConfig::default()).resolve();
                    let task_id = format!("{}-default", executor_name);
                    let task_config = ExecutorTaskConfig {
                        name: task_id.clone(),
                        source: String::new(),
                        language: String::new(),
                        params: HashMap::new(),
                        environment: EnvironmentConfig::default(),
                        merge_strategy: String::new(),
                    };
                    let context = TaskContext {
                        task_id: task_id.clone(),
                        blackboard: self.blackboard.clone(),
                        task_config,
                        dependency_provenances: dependency_provenances.clone(),
                        incremental,
                        resolved_environment: resolved,
                    };

                    let output = executor.execute(context)?;

                    // Process any pending gRPC events before moving to next executor
                    self.drain_events().await;

                    if let Some(ref prov) = output.provenance {
                        provenance_map.insert(executor_name.clone(), prov.clone());
                    }
                    if let Some(ref mut h) = hook {
                        h(&task_id, &output, self.blackboard.graph());
                    }
                    all_outputs.push(output);
                } else {
                    for task_config in tasks {
                        let resolved = executor_env.overlay(&task_config.environment).resolve();
                        let task_id = format!("{}-{}", executor_name, task_config.name);
                        let context = TaskContext {
                            task_id: task_id.clone(),
                            blackboard: self.blackboard.clone(),
                            task_config: task_config.clone(),
                            dependency_provenances: dependency_provenances.clone(),
                            incremental,
                            resolved_environment: resolved,
                        };

                        let output = executor.execute(context)?;

                        // Process any pending gRPC events after each task
                        self.drain_events().await;

                        if let Some(ref prov) = output.provenance {
                            provenance_map.insert(executor_name.clone(), prov.clone());
                        }
                        if let Some(ref mut h) = hook {
                            h(&task_id, &output, self.blackboard.graph());
                        }
                        all_outputs.push(output);
                    }
                }
            }
        }

        Ok((self, all_outputs))
    }

    /// Drain all pending events from the gRPC channel without blocking.
    /// This ensures that GraphFragment messages from gRPC workers are merged
    /// into the blackboard before we proceed to the next executor.
    async fn drain_events(&mut self) {
        while let Ok(event) = self.event_rx.try_recv() {
            self.handle_event(event).await;
        }
    }

    /// Handle a single orchestration event.
    async fn handle_event(&mut self, event: OrchestrationEvent) {
        match event {
            OrchestrationEvent::WorkerConnected { worker_id, channel } => {
                log::info!(target: "aunic::orchestrator", "[WORKER] {} connected", worker_id);
                self.worker_channels.insert(worker_id.clone(), channel);
                self.process_pending_tasks(&worker_id).await;
                let _ = self.outbound_tx.send(OutboundEvent::WorkerConnected {
                    worker_id: worker_id.clone(),
                });
            }
            OrchestrationEvent::WorkerReady { worker_id } => {
                let _ = self.outbound_tx.send(OutboundEvent::WorkerReady {
                    worker_id: worker_id.clone(),
                });
            }
            OrchestrationEvent::TaskCompleted { worker_id, trace_id, result } => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] completed by worker {} with result: {:?}", trace_id, worker_id, result);
                self.handle_task_completed(trace_id.clone(), result.clone()).await;
                let _ = self.outbound_tx.send(OutboundEvent::TaskCompleted {
                    worker_id,
                    trace_id,
                    result,
                });
            }
            OrchestrationEvent::TaskYield { worker_id, trace_id, yield_reason } => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] yielded by worker {} (reason: {})", trace_id, worker_id, yield_reason);
                self.handle_task_yield(trace_id, yield_reason).await;
            }
            OrchestrationEvent::GraphFragmentReceived { worker_id, trace_id, nodes, edges } => {
                let (n, e) = self.blackboard.merge_fragment(&trace_id, nodes, edges, None);
                log::info!(target: "aunic::orchestrator", "[GRAPH] Fragment from worker {} trace {}: +{} nodes, +{} edges", worker_id, trace_id, n, e);
                let (total_nodes, total_edges) = self.blackboard.graph_stats();
                let _ = self.outbound_tx.send(OutboundEvent::GraphFragmentReceived {
                    worker_id,
                    trace_id,
                    node_count: n,
                    edge_count: e,
                });
                let _ = self.outbound_tx.send(OutboundEvent::GraphUpdated {
                    node_count: total_nodes,
                    edge_count: total_edges,
                });
            }
            OrchestrationEvent::SubmitTask { worker_id, trace_id, interaction_type, parameters, reply_to } => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] submitting to worker {} (interaction: {}, params: {:?})", trace_id, worker_id, interaction_type, parameters);
                self.handle_submit_task(&worker_id, &trace_id, &interaction_type, &parameters, reply_to).await;
                let _ = self.outbound_tx.send(OutboundEvent::TaskStarted {
                    worker_id,
                    trace_id,
                    interaction_type,
                });
            }
            OrchestrationEvent::ResumeTask { worker_id, trace_id, target_function } => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] resuming on worker {} -> {}", trace_id, worker_id, target_function);
                self.handle_resume_task(&worker_id, &trace_id, &target_function).await;
            }
            OrchestrationEvent::GraphQuery { query_type, reply_to } => {
                self.handle_graph_query(query_type, reply_to).await;
            }
            OrchestrationEvent::Shutdown => {
                log::info!(target: "aunic::orchestrator", "[ORCHESTRATOR] Shutdown requested");
            }
        }
    }
}
