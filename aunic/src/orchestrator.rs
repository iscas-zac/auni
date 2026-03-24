use std::sync::Arc;

use dashmap::DashMap;
use tokio::sync::{mpsc, oneshot};

use crate::worker_manager::WorkerManager;
use crate::pb::OrchestrationMessage;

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
}

enum TaskState {
    WaitingForConnection {
        reply_to: oneshot::Sender<String>,
        connection_notifier: oneshot::Sender<()>,
        interaction: String,
        params: Vec<String>,
    },
    WaitingForResponse {
        reply_to: oneshot::Sender<String>,
    },
    Yielded {
        reply_to: oneshot::Sender<String>,
        yield_reason: String,
        context: String,
    },
    Failed {
        reply_to: oneshot::Sender<String>,
        error: String,
        context: String,
    },
}

impl TaskState {
    fn is_waiting_for_connection(&self) -> bool {
        matches!(self, TaskState::WaitingForConnection { .. })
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
        self.data.insert(key, value);
    }
    
    pub fn get(&self, key: &str) -> Option<String> {
        self.data.get(key).map(|v| v.clone())
    }
}

pub struct Orchestrator {
    event_rx: mpsc::Receiver<OrchestrationEvent>,
    blackboard: Arc<GlobalBlackboard>,
    worker_manager: Arc<tokio::sync::Mutex<WorkerManager>>,
    worker_channels: DashMap<String, mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>>,
    tasks: DashMap<String, TaskState>,
    pending_tasks_by_worker: DashMap<String, Vec<String>>,
}

impl Orchestrator {
    pub fn new(worker_manager: WorkerManager, event_rx: mpsc::Receiver<OrchestrationEvent>) -> Self {
        Self {
            event_rx,
            blackboard: Arc::new(GlobalBlackboard::new()),
            worker_manager: Arc::new(tokio::sync::Mutex::new(worker_manager)),
            worker_channels: DashMap::new(),
            tasks: DashMap::new(),
            pending_tasks_by_worker: DashMap::new(),
        }
    }

    pub fn new_with_blackboard(worker_manager: WorkerManager, event_rx: mpsc::Receiver<OrchestrationEvent>, blackboard: Arc<GlobalBlackboard>) -> Self {
        Self {
            event_rx,
            blackboard,
            worker_manager: Arc::new(tokio::sync::Mutex::new(worker_manager)),
            worker_channels: DashMap::new(),
            tasks: DashMap::new(),
            pending_tasks_by_worker: DashMap::new(),
        }
    }

    pub async fn run(mut self) {
        while let Some(event) = self.event_rx.recv().await {
            match event {
                OrchestrationEvent::WorkerConnected { worker_id, channel } => {
                    log::info!(target: "aunic::orchestrator", "Worker connected: {}", worker_id);
                    self.worker_channels.insert(worker_id.clone(), channel);
                    self.process_pending_tasks(&worker_id).await;
                }
                OrchestrationEvent::WorkerReady { worker_id } => {
                    log::info!(target: "aunic::orchestrator", "Worker ready: {}", worker_id);
                }
                OrchestrationEvent::TaskCompleted { worker_id, trace_id, result } => {
                    log::info!(target: "aunic::orchestrator", "Task completed by {}: {} with result: {}", worker_id, trace_id, result);
                    self.handle_task_completed(trace_id, result).await;
                }
                OrchestrationEvent::TaskYield { worker_id, trace_id, yield_reason } => {
                    log::info!(target: "aunic::orchestrator", "Task yielded by {}: {} (reason: {})", worker_id, trace_id, yield_reason);
                    self.handle_task_yield(worker_id, trace_id, yield_reason).await;
                }
                OrchestrationEvent::SubmitTask { worker_id, trace_id, interaction, params, reply_to } => {
                    log::info!(target: "aunic::orchestrator", "Task submitted: {} from {} (interaction: {})", trace_id, worker_id, interaction);
                    self.handle_submit_task(&worker_id, &trace_id, &interaction, &params, reply_to).await;
                }
                OrchestrationEvent::ResumeTask { worker_id, trace_id, target_function } => {
                    log::info!(target: "aunic::orchestrator", "Resume task: {} on {} -> {}", trace_id, worker_id, target_function);
                    self.handle_resume_task(&worker_id, &trace_id, &target_function).await;
                }
            }
        }
    }

    async fn handle_submit_task(
        &self,
        worker_id: &str,
        trace_id: &str,
        interaction: &str,
        params: &[String],
        reply_to: oneshot::Sender<String>,
    ) {
        let (worker_alive, interaction_config) = {
            let mut manager = self.worker_manager.lock().await;
            let alive = manager.is_worker_alive(worker_id);
            let config = manager.get_interaction(worker_id, interaction).cloned();
            (alive, config)
        };

        if interaction_config.is_none() {
            log::error!(target: "aunic::orchestrator", "Interaction '{}' not found for worker '{}'", interaction, worker_id);
            self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                reply_to,
                error: format!("Interaction '{}' not found", interaction),
                context: format!("worker_id={}, trace_id={}", worker_id, trace_id),
            });
            return;
        }

        if !worker_alive {
            log::info!(target: "aunic::orchestrator", "Spawning worker: {}", worker_id);
            let mut manager = self.worker_manager.lock().await;
            if let Err(e) = manager.spawn_worker_if_needed(worker_id) {
                log::error!(target: "aunic::orchestrator", "Failed to spawn worker: {}", e);
                self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                    reply_to,
                    error: format!("Failed to spawn worker: {}", e),
                    context: format!("worker_id={}, trace_id={}", worker_id, trace_id),
                });
                return;
            }
        }

        if let Some(channel) = self.worker_channels.get(worker_id) {
            log::info!(target: "aunic::orchestrator", "Worker channel found, sending task directly");
            self.send_task_to_channel(worker_id, trace_id, interaction, params, reply_to, &channel).await;
        } else {
            log::warn!(target: "aunic::orchestrator", "Worker channel not found for: {}, task entering WaitingForConnection state", worker_id);

            let (connection_notifier, connection_rx) = oneshot::channel();
            
            self.tasks.insert(trace_id.to_string(), TaskState::WaitingForConnection {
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
            let worker_id_clone = worker_id.to_string();
            tokio::spawn(async move {
                if connection_rx.await.is_ok() {
                    log::info!(target: "aunic::orchestrator", "Connection notified for pending task {} on worker {}", trace_id_clone, worker_id_clone);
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

        let msg = OrchestrationMessage {
            trace_id: trace_id.to_string(),
            payload: Some(crate::pb::orchestration_message::Payload::StartTask(crate::pb::StartTaskCommand {
                function_signature,
                project_path: ".".to_string(),
            })),
        };

        match channel.send(Ok(msg)).await {
            Ok(()) => {
                self.tasks.insert(trace_id.to_string(), TaskState::WaitingForResponse { reply_to });
            }
            Err(e) => {
                log::error!(target: "aunic::orchestrator", "Failed to send task {} to worker {}: {}", trace_id, worker_id, e);
                self.tasks.insert(trace_id.to_string(), TaskState::Failed {
                    reply_to,
                    error: format!("Channel send failed: {}", e),
                    context: format!("worker_id={}, trace_id={}, interaction={}, stage=send", worker_id, trace_id, interaction),
                });
            }
        }
    }

    async fn process_pending_tasks(&self, worker_id: &str) {
        if let Some((_, pending_trace_ids)) = self.pending_tasks_by_worker.remove(worker_id) {
            log::info!(target: "aunic::orchestrator", "Processing {} pending tasks for worker {}", pending_trace_ids.len(), worker_id);

            if let Some(channel) = self.worker_channels.get(worker_id) {
                for trace_id in pending_trace_ids {
                    if let Some((_, state)) = self.tasks.remove(&trace_id) {
                        if state.is_waiting_for_connection() {
                            let (reply_to, connection_notifier, interaction, params) = match state {
                                TaskState::WaitingForConnection { reply_to, connection_notifier, interaction, params } => (reply_to, connection_notifier, interaction, params),
                                _ => unreachable!(),
                            };
                            
                            let function_signature = if params.is_empty() {
                                interaction.clone()
                            } else {
                                format!("{}:{}", interaction, params.join(","))
                            };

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
                                    self.tasks.insert(trace_id.clone(), TaskState::WaitingForResponse { reply_to });
                                    log::info!(target: "aunic::orchestrator", "Pending task {} sent successfully", trace_id);
                                }
                                Err(e) => {
                                    log::error!(target: "aunic::orchestrator", "Failed to send pending task {}: {}", trace_id, e);
                                    self.tasks.insert(trace_id.clone(), TaskState::Failed {
                                        reply_to,
                                        error: format!("Channel send failed after connection: {}", e),
                                        context: format!("worker_id={}, trace_id={}, stage=pending_send", worker_id, trace_id),
                                    });
                                }
                            }
                        }
                    }
                }
            } else {
                log::error!(target: "aunic::orchestrator", "Worker channel not found after WorkerConnected event for {}", worker_id);
            }
        }
    }

    async fn handle_task_completed(&self, trace_id: String, result: String) {
        self.blackboard.set(trace_id.clone(), result.clone());
        
        if let Some((_, state)) = self.tasks.remove(&trace_id) {
            match state {
                TaskState::WaitingForResponse { reply_to } => {
                    log::info!(target: "aunic::orchestrator", "Task {} completed, sending response: {}", trace_id, result);
                    let _ = reply_to.send(result);
                }
                TaskState::Yielded { reply_to, .. } => {
                    log::info!(target: "aunic::orchestrator", "Yielded task {} completed with result: {}", trace_id, result);
                    let _ = reply_to.send(result);
                }
                TaskState::WaitingForConnection { reply_to, .. } => {
                    log::error!(target: "aunic::orchestrator", "Task {} received completion but is still in WaitingForConnection state", trace_id);
                    let _ = reply_to.send(format!("Error: task completed while waiting for connection"));
                }
                TaskState::Failed { reply_to, error, context } => {
                    log::error!(target: "aunic::orchestrator", "Task {} received completion but already failed. Error: {}, Context: {}", trace_id, error, context);
                    let _ = reply_to.send(format!("Error: task already failed - {} (context: {})", error, context));
                }
            }
        } else {
            log::warn!(target: "aunic::orchestrator", "Task {} completed but not found in task map", trace_id);
        }
    }

    async fn handle_task_yield(&self, worker_id: String, trace_id: String, yield_reason: String) {
        if let Some((_, state)) = self.tasks.remove(&trace_id) {
            let reply_to = match state {
                TaskState::WaitingForResponse { reply_to } => reply_to,
                TaskState::Yielded { reply_to, .. } => reply_to,
                _ => {
                    log::error!(target: "aunic::orchestrator", "Task {} yielded but not in correct state", trace_id);
                    return;
                }
            };
            
            let context = self.blackboard.get(&trace_id).unwrap_or_default();
            
            self.blackboard.set(format!("{}_yield", trace_id), yield_reason.clone());
            
            self.tasks.insert(trace_id.clone(), TaskState::Yielded {
                reply_to,
                yield_reason: yield_reason.clone(),
                context: context.clone(),
            });
            
            log::info!(target: "aunic::orchestrator", "Task {} yielded, waiting for resume. Context: {}", trace_id, context);
        } else {
            log::warn!(target: "aunic::orchestrator", "Task {} yielded but not found in task map", trace_id);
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
                    log::info!(target: "aunic::orchestrator", "Resume command sent to {} for task {}", worker_id, trace_id);
                    
                    if let Some((_, state)) = self.tasks.remove(trace_id) {
                        if let TaskState::Yielded { reply_to, .. } = state {
                            self.tasks.insert(trace_id.to_string(), TaskState::WaitingForResponse { reply_to });
                            log::info!(target: "aunic::orchestrator", "Task {} state updated from Yielded to WaitingForResponse", trace_id);
                        }
                    }
                }
                Err(e) => {
                    log::error!(target: "aunic::orchestrator", "Failed to send resume command: {}", e);
                }
            }
        } else {
            log::error!(target: "aunic::orchestrator", "Worker channel not found for resume: {}", worker_id);
        }
    }
}
