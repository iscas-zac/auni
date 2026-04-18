use std::sync::Arc;

use dashmap::DashMap;
use tokio::sync::{mpsc, oneshot, broadcast};

use crate::worker_manager::WorkerManager;
use crate::pb::OrchestrationMessage;
use crate::graph::{Graph, NodeId, Edge, Relation, Confidence, Provenance, NodeType};

pub enum OrchestrationEvent {
    WorkerConnected {
        worker_id: String,
        channel: mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>,
    },
    WorkerReady { worker_id: String },
    TaskCompleted { worker_id: String, trace_id: String, result: String },
    TaskYield { worker_id: String, trace_id: String, yield_reason: String },
    SubmitTask {
        worker_id: String,
        trace_id: String,
        interaction: String,
        params: Vec<String>,
        reply_to: oneshot::Sender<String>,
    },
    ResumeTask {
        worker_id: String,
        trace_id: String,
        target_function: String,
    },
    EdgeDiscovered {
        from_node: String,
        to_node: String,
        relation: Relation,
        confidence: Confidence,
        provenance: Provenance,
    },
    NodeDiscovered {
        node_type: NodeType,
        node_name: String,
    },
    GraphQuery {
        query_type: GraphQueryType,
        reply_to: oneshot::Sender<GraphQueryResult>,
    },
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum GraphQueryType {
    AllNodes,
    NodeById { id: NodeId },
    Successors { node_id: NodeId },
    Predecessors { node_id: NodeId },
    NodesByType { node_type: NodeType },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum GraphQueryResult {
    Nodes { nodes: Vec<crate::graph::Node> },
    Edges { edges: Vec<Edge> },
    NodeIds { ids: Vec<NodeId> },
    Empty,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum OutboundEvent {
    WorkerConnected { worker_id: String },
    WorkerDisconnected { worker_id: String },
    WorkerReady { worker_id: String },
    TaskStarted { worker_id: String, trace_id: String, interaction: String },
    TaskCompleted { worker_id: String, trace_id: String, result: String },
    TaskFailed { worker_id: String, trace_id: String, error: String },
    EdgeDiscovered { from_node: String, to_node: String, relation: String },
    GraphUpdated { node_count: usize, edge_count: usize },
}


enum TaskState {
    WaitingForConnection {
        worker_id: String,
        reply_to: oneshot::Sender<String>,
        connection_notifier: oneshot::Sender<()>,
        interaction: String,
        params: Vec<String>,
    },
    WaitingForResponse {
        worker_id: String,
        reply_to: oneshot::Sender<String>,
    },
    Yielded {
        worker_id: String,
        reply_to: oneshot::Sender<String>,
        yield_reason: String,
        context: String,
    },
    Failed {
        worker_id: String,
        reply_to: oneshot::Sender<String>,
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
}

impl GlobalBlackboard {
    pub fn new() -> Self {
        Self {
            data: DashMap::new(),
        }
    }

    pub fn set(&self, key: String, value: String) {
        log::info!(target: "aunic::blackboard", "[BLACKBOARD] SET {} = {}", key, value);
        self.data.insert(key, value);
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let result = self.data.get(key).map(|v| v.clone());
        if let Some(ref v) = result {
            log::info!(target: "aunic::blackboard", "[BLACKBOARD] GET {} = {}", key, v);
        } else {
            log::info!(target: "aunic::blackboard", "[BLACKBOARD] GET {} = null", key);
        }
        result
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
    graph: Arc<Graph>,
    node_name_to_id: DashMap<String, NodeId>,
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
            graph: Arc::new(Graph::new()),
            node_name_to_id: DashMap::new(),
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
            graph: Arc::new(Graph::new()),
            node_name_to_id: DashMap::new(),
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
            graph: Arc::new(Graph::new()),
            node_name_to_id: DashMap::new(),
        }
    }


    pub async fn run(mut self) {
        log::info!(target: "aunic::orchestrator", "[ORCHESTRATOR] Starting event loop");
        while let Some(event) = self.event_rx.recv().await {
            match event {
                OrchestrationEvent::WorkerConnected { worker_id, channel } => {
                    log::info!(target: "aunic::orchestrator", "[WORKER] {} connected", worker_id);
                    log::info!(target: "aunic::orchestrator", "outbound_tx len: {}", self.outbound_tx.len());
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
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE] Task completed by worker {} with result: {}", trace_id, worker_id, result);
                    self.handle_task_completed(trace_id.clone(), result.clone()).await;
                    let _ = self.outbound_tx.send(OutboundEvent::TaskCompleted {
                        worker_id,
                        trace_id,
                        result,
                    });
                }
                OrchestrationEvent::TaskYield { worker_id, trace_id, yield_reason } => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE] Task yielded by worker {} (reason: {})", trace_id, worker_id, yield_reason);
                    self.handle_task_yield(trace_id, yield_reason).await;
                }
                OrchestrationEvent::SubmitTask { worker_id, trace_id, interaction, params, reply_to } => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [SUBMIT] Submitting task from worker {} (interaction: {}, params: {:?})", trace_id, worker_id, interaction, params);
                    self.handle_submit_task(&worker_id, &trace_id, &interaction, &params, reply_to).await;
                    let _ = self.outbound_tx.send(OutboundEvent::TaskStarted {
                        worker_id,
                        trace_id,
                        interaction,
                    });
                }
                OrchestrationEvent::ResumeTask { worker_id, trace_id, target_function } => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [RESUME] Resuming task on worker {} -> {}", trace_id, worker_id, target_function);
                    self.handle_resume_task(&worker_id, &trace_id, &target_function).await;
                }
                OrchestrationEvent::EdgeDiscovered { from_node, to_node, relation, confidence, provenance } => {
                    log::info!(target: "aunic::orchestrator", "[GRAPH] Edge discovered: {} -> {} ({:?})", from_node, to_node, relation);
                    self.handle_edge_discovered(from_node, to_node, relation, confidence, provenance).await;
                }
                OrchestrationEvent::NodeDiscovered { node_type, node_name } => {
                    log::info!(target: "aunic::orchestrator", "[GRAPH] Node discovered: {} ({:?})", node_name, node_type);
                    self.handle_node_discovered(node_type, node_name).await;
                }
                OrchestrationEvent::GraphQuery { query_type, reply_to } => {
                    log::info!(target: "aunic::orchestrator", "[GRAPH] Query received: {:?}", query_type);
                    self.handle_graph_query(query_type, reply_to).await;
                }
                OrchestrationEvent::Shutdown => {
                    log::info!(target: "aunic::orchestrator", "[ORCHESTRATOR] Shutdown requested");
                    break;
                }
            }
        }
    }

    fn task_state_transition(&self, trace_id: &str, from_state: Option<&'static str>, to_state: &'static str, reason: &str) {
        match from_state {
            Some(from) => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE_TRANSITION] {} -> {} ({})", trace_id, from, to_state, reason);
            }
            None => {
                log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE_TRANSITION] (none) -> {} ({})", trace_id, to_state, reason);
            }
        }
    }

    fn task_removed(&self, trace_id: &str, reason: &str) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] [REMOVED] Task removed from map ({})", trace_id, reason);
    }

    async fn handle_submit_task(
        &self,
        worker_id: &str,
        trace_id: &str,
        interaction: &str,
        params: &[String],
        reply_to: oneshot::Sender<String>,
    ) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Creating task (worker: {}, interaction: {})", trace_id, worker_id, interaction);

        let (worker_alive, interaction_config) = {
            let mut manager = self.worker_manager.lock().await;
            let alive = manager.is_worker_alive(worker_id);
            let config = manager.get_interaction(worker_id, interaction).cloned();
            (alive, config)
        };

        if interaction_config.is_none() {
            self.task_state_transition(trace_id, None, "failed", "interaction not found");
            log::error!(target: "aunic::orchestrator", "[TASK:{}] [STATE:failed] Interaction '{}' not found for worker '{}'", trace_id, interaction, worker_id);
            self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                worker_id: worker_id.to_string(),
                reply_to,
                error: format!("Interaction '{}' not found", interaction),
                context: format!("worker_id={}, trace_id={}", worker_id, trace_id),
            });
            return;
        }

        if !worker_alive {
            log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Worker {} not alive, spawning...", trace_id, worker_id);
            let mut manager = self.worker_manager.lock().await;
            match manager.spawn_worker_if_needed(worker_id) {
                Ok(worker_id_str) => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Worker {} spawned/verified: {}", trace_id, worker_id, worker_id_str);
                }
                Err(e) => {
                    self.task_state_transition(trace_id, None, "failed", "worker spawn failed");
                    log::error!(target: "aunic::orchestrator", "[TASK:{}] [STATE:failed] Failed to spawn worker: {}", trace_id, e);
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
            log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Worker channel found, sending task directly", trace_id);
            self.send_task_to_channel(worker_id, trace_id, interaction, params, reply_to, &channel).await;
        } else {
            log::warn!(target: "aunic::orchestrator", "[TASK:{}] [STATE:waiting_for_connection] Worker channel not found, queuing task", trace_id);

            let (connection_notifier, connection_rx) = oneshot::channel();

            self.task_state_transition(trace_id, None, "waiting_for_connection", "worker channel not ready");
            self.tasks.insert(trace_id.to_string(), TaskState::WaitingForConnection {
                worker_id: worker_id.to_string(),
                reply_to,
                connection_notifier,
                interaction: interaction.to_string(),
                params: params.to_vec(),
            });

            self.pending_tasks_by_worker
                .entry(worker_id.to_string())
                .or_insert_with(Vec::new)
                .push(trace_id.to_string());

            let trace_id_clone = trace_id.to_string();
            tokio::spawn(async move {
                if connection_rx.await.is_ok() {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Connection notified for pending task", trace_id_clone);
                } else {
                    log::warn!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Connection notification failed", trace_id_clone);
                }
            });
        }
    }

    async fn send_task_to_channel(
        &self,
        worker_id: &str,
        trace_id: &str,
        interaction: &str,
        params: &[String],
        reply_to: oneshot::Sender<String>,
        channel: &mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>,
    ) {
        let function_signature = if params.is_empty() {
            interaction.to_string()
        } else {
            format!("{}:{}", interaction, params.join(","))
        };

        log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:sending] Sending to worker {} (function: {})", trace_id, worker_id, function_signature);

        let msg = OrchestrationMessage {
            trace_id: trace_id.to_string(),
            payload: Some(crate::pb::orchestration_message::Payload::StartTask(crate::pb::StartTaskCommand {
                function_signature,
                project_path: ".".to_string(),
            })),
        };

        match channel.send(Ok(msg)).await {
            Ok(()) => {
                self.task_state_transition(trace_id, None, "waiting_for_response", "task sent to worker");
                log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:waiting_for_response] Task sent successfully, awaiting response", trace_id);
                self.tasks.insert(trace_id.to_string(), TaskState::WaitingForResponse {
                    worker_id: worker_id.to_string(),
                    reply_to,
                });
            }
            Err(e) => {
                self.task_state_transition(trace_id, None, "failed", "channel send failed");
                log::error!(target: "aunic::orchestrator", "[TASK:{}] [STATE:failed] Failed to send task: {}", trace_id, e);
                self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                    worker_id: worker_id.to_string(),
                    reply_to,
                    error: format!("Channel send failed: {}", e),
                    context: format!("worker_id={}, trace_id={}, interaction={}, stage=send", worker_id, trace_id, interaction),
                });
            }
        }
    }

    async fn process_pending_tasks(&self, worker_id: &str) {
        let pending_trace_ids: Vec<String> = match self.pending_tasks_by_worker.remove(worker_id) {
            Some((_, trace_ids)) => trace_ids,
            None => return,
        };

        log::info!(target: "aunic::orchestrator", "[WORKER:{}] [PENDING] Processing {} pending tasks: {:?}", worker_id, pending_trace_ids.len(), pending_trace_ids);

        if let Some(channel) = self.worker_channels.get(worker_id) {
            for trace_id in pending_trace_ids {
                let mut task_state = match self.tasks.get_mut(&trace_id) {
                    Some(state) => state,
                    None => {
                        log::warn!(target: "aunic::orchestrator", "[TASK:{}] [ERROR] Task not found in tasks map", trace_id);
                        continue;
                    }
                };

                if !task_state.is_waiting_for_connection() {
                    log::warn!(target: "aunic::orchestrator", "[TASK:{}] [STATE] Task is not in WaitingForConnection state (current: {})", trace_id, task_state.state_name());
                    continue;
                }

                let (reply_to, connection_notifier, interaction, params) = match std::mem::replace(&mut *task_state, TaskState::Failed {
                    worker_id: worker_id.to_string(),
                    reply_to: oneshot::channel().0,
                    error: "state machine error".to_string(),
                    context: trace_id.clone(),
                }) {
                    TaskState::WaitingForConnection { worker_id: _, reply_to, connection_notifier, interaction, params } => (reply_to, connection_notifier, interaction, params),
                    _ => unreachable!(),
                };

                let function_signature = if params.is_empty() {
                    interaction.clone()
                } else {
                    format!("{}:{}", interaction, params.join(","))
                };

                log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:sending] Sending pending task (function: {})", trace_id, function_signature);

                let msg = OrchestrationMessage {
                    trace_id: trace_id.clone(),
                    payload: Some(crate::pb::orchestration_message::Payload::StartTask(crate::pb::StartTaskCommand {
                        function_signature,
                        project_path: ".".to_string(),
                    })),
                };

                match channel.send(Ok(msg)).await {
                    Ok(()) => {
                        let _ = connection_notifier.send(());
                        self.task_state_transition(&trace_id, Some("waiting_for_connection"), "waiting_for_response", "pending task sent after connection");
                        *task_state = TaskState::WaitingForResponse {
                            worker_id: worker_id.to_string(),
                            reply_to,
                        };
                        log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:waiting_for_response] Pending task sent successfully", trace_id);
                    }
                    Err(e) => {
                        self.task_state_transition(&trace_id, Some("waiting_for_connection"), "failed", "channel send failed after connection");
                        log::error!(target: "aunic::orchestrator", "[TASK:{}] [STATE:failed] Failed to send pending task: {}", trace_id, e);
                        *task_state = TaskState::Failed {
                            worker_id: worker_id.to_string(),
                            reply_to,
                            error: format!("Channel send failed after connection: {}", e),
                            context: format!("worker_id={}, trace_id={}, stage=pending_send", worker_id, trace_id),
                        };
                    }
                }
            }
        } else {
            log::error!(target: "aunic::orchestrator", "[WORKER:{}] [ERROR] Worker channel not found after WorkerConnected event", worker_id);
        }
    }

    async fn handle_task_completed(&self, trace_id: String, result: String) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE] Task completing, storing result in blackboard", trace_id);
        self.blackboard.set(trace_id.clone(), result.clone());

        if let Some((_, state)) = self.tasks.remove(&trace_id) {
            let state_name = state.state_name();
            log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:{}] Found task in task map, sending response", trace_id, state_name);

            match state {
                TaskState::WaitingForResponse { worker_id, reply_to } => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:completed] Task completed successfully (worker: {}), sending response: {}", trace_id, worker_id, result);
                    let _ = reply_to.send(result);
                }
                TaskState::Yielded { worker_id, reply_to, yield_reason, context } => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:completed] Yielded task completed (worker: {}) with result: {} (yield_reason: {}, context: {})", trace_id, worker_id, result, yield_reason, context);
                    let _ = reply_to.send(result);
                }
                TaskState::WaitingForConnection { worker_id, reply_to, .. } => {
                    log::error!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:error] Task completed but is still in WaitingForConnection state (worker: {})", trace_id, worker_id);
                    let _ = reply_to.send(format!("Error: task completed while waiting for connection"));
                }
                TaskState::Failed { worker_id, reply_to, error, context } => {
                    log::error!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:error] Task received completion but already failed (worker: {}). Error: {}, Context: {}", trace_id, worker_id, error, context);
                    let _ = reply_to.send(format!("Error: task already failed - {} (context: {})", error, context));
                }
            }

            self.task_removed(&trace_id, "task completed");
        } else {
            // log::warn!(target: "aunic::orchestrator", "{:?}", self.tasks.iter().map(|e| (e.key().clone(), e.value().state_name().to_string())).collect::<Vec<_>>());
            log::warn!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:warning] Task completed but not found in task map", trace_id);
        }
    }

    async fn handle_task_yield(&self, trace_id: String, yield_reason: String) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:yielding] Task yielding (reason: {})", trace_id, yield_reason);

        if let Some(mut state) = self.tasks.get_mut(&trace_id) {
            let current_state_name = state.state_name();
            log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:{}] Current state before yield", trace_id, current_state_name);

            let (reply_to, context, worker_id) = match std::mem::replace(&mut *state, TaskState::Failed {
                worker_id: "unknown".to_string(),
                reply_to: oneshot::channel().0,
                error: "state machine error".to_string(),
                context: trace_id.clone(),
            }) {
                TaskState::WaitingForResponse { worker_id, reply_to } => (reply_to, self.blackboard.get(&trace_id).unwrap_or_default(), worker_id),
                TaskState::Yielded { worker_id, reply_to, yield_reason: _, context } => (reply_to, context, worker_id),
                _ => {
                    log::error!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:error] Task yielded but not in correct state (current: {})", trace_id, current_state_name);
                    return;
                }
            };

            self.blackboard.set(format!("{}_yield", trace_id), yield_reason.clone());

            log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:yielded] Task state changed (yield_reason: {}, context: {})", trace_id, yield_reason, context);

            self.task_state_transition(&trace_id, Some(current_state_name), "yielded", &format!("yield_reason={}", yield_reason));
            *state = TaskState::Yielded {
                worker_id,
                reply_to,
                yield_reason: yield_reason.clone(),
                context: context.clone(),
            };

            log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:yielded] Task now waiting for resume", trace_id);
        } else {
            log::warn!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:warning] Task yielded but not found in task map", trace_id);
        }
    }

    async fn handle_resume_task(
        &self,
        worker_id: &str,
        trace_id: &str,
        target_function: &str,
    ) {
        log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:resuming] Sending resume command to worker {} (target: {})", trace_id, worker_id, target_function);

        if let Some(channel) = self.worker_channels.get(worker_id) {
            let msg = OrchestrationMessage {
                trace_id: trace_id.to_string(),
                payload: Some(crate::pb::orchestration_message::Payload::ResumeTask(crate::pb::ResumeTaskCommand {
                    target_function: target_function.to_string(),
                })),
            };

            match channel.send(Ok(msg)).await {
                Ok(()) => {
                    log::info!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:resuming] Resume command sent successfully", trace_id);

                    if let Some(mut state) = self.tasks.get_mut(trace_id) {
                        let current_state = state.state_name();
                        if let TaskState::Yielded { worker_id, reply_to, .. } = std::mem::replace(&mut *state, TaskState::Failed {
                            worker_id: worker_id.to_string(),
                            reply_to: oneshot::channel().0,
                            error: "state machine error".to_string(),
                            context: trace_id.to_string(),
                        }) {
                            self.task_state_transition(trace_id, Some(current_state), "waiting_for_response", "task resumed");
                            log::info!(target: "aunic::orchestrator", "[TASK:{}] [STATE:waiting_for_response] Task state updated from {} to WaitingForResponse (worker: {})", trace_id, current_state, worker_id);
                            *state = TaskState::WaitingForResponse { worker_id, reply_to };
                        } else {
                            log::warn!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:warning] Task is not in Yielded state (current: {})", trace_id, current_state);
                        }
                    }
                }
                Err(e) => {
                    log::error!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:error] Failed to send resume command: {}", trace_id, e);
                }
            }
        } else {
            log::error!(target: "aunic::orchestrator", "[TASK:{}] [LIFECYCLE:error] Worker channel not found for resume: {}", trace_id, worker_id);
        }
    }

    async fn handle_node_discovered(
        &self,
        node_type: NodeType,
        node_name: String,
    ) {
        if !self.node_name_to_id.contains_key(&node_name) {
            let node_id = self.graph.create_node(node_type.clone(), node_name.clone());
            self.node_name_to_id.insert(node_name.clone(), node_id);
            
            log::info!(target: "aunic::orchestrator", "[GRAPH] Created node: {} (id: {:?})", node_name, node_id);
            
            let _ = self.outbound_tx.send(OutboundEvent::GraphUpdated {
                node_count: self.graph.node_count(),
                edge_count: self.graph.edge_count(),
            });
        }
    }

    async fn handle_edge_discovered(
        &self,
        from_node: String,
        to_node: String,
        relation: Relation,
        confidence: Confidence,
        provenance: Provenance,
    ) {
        let from_id = if let Some(id) = self.node_name_to_id.get(&from_node) {
            *id
        } else {
            let id = self.graph.create_node(NodeType::new("unknown"), from_node.clone());
            self.node_name_to_id.insert(from_node.clone(), id);
            id
        };

        let to_id = if let Some(id) = self.node_name_to_id.get(&to_node) {
            *id
        } else {
            let id = self.graph.create_node(NodeType::new("unknown"), to_node.clone());
            self.node_name_to_id.insert(to_node.clone(), id);
            id
        };

        self.graph.create_edge(from_id, to_id, relation, confidence, provenance.clone());
        
        log::info!(target: "aunic::orchestrator", "[GRAPH] Created edge: {} -> {}", from_node, to_node);
        
        let _ = self.outbound_tx.send(OutboundEvent::EdgeDiscovered {
            from_node,
            to_node,
            relation: provenance.tool_name,
        });
        
        let _ = self.outbound_tx.send(OutboundEvent::GraphUpdated {
            node_count: self.graph.node_count(),
            edge_count: self.graph.edge_count(),
        });
    }

    async fn handle_graph_query(
        &self,
        query_type: GraphQueryType,
        reply_to: oneshot::Sender<GraphQueryResult>,
    ) {
        let result = match query_type {
            GraphQueryType::AllNodes => {
                GraphQueryResult::Nodes {
                    nodes: self.graph.all_nodes(),
                }
            }
            GraphQueryType::NodeById { id } => {
                match self.graph.get_node(id) {
                    Some(node) => GraphQueryResult::Nodes { nodes: vec![node] },
                    None => GraphQueryResult::Empty,
                }
            }
            GraphQueryType::Successors { node_id } => {
                GraphQueryResult::NodeIds {
                    ids: self.graph.successors(node_id),
                }
            }
            GraphQueryType::Predecessors { node_id } => {
                GraphQueryResult::NodeIds {
                    ids: self.graph.predecessors(node_id),
                }
            }
            GraphQueryType::NodesByType { node_type } => {
                GraphQueryResult::Nodes {
                    nodes: self.graph.find_nodes_by_type(&node_type),
                }
            }
        };
        
        let _ = reply_to.send(result);
    }
}
