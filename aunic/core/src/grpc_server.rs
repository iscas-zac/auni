use std::net::SocketAddr;
use std::sync::Arc;

use tonic::transport::Server;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;

use crate::orchestrator::{OrchestrationEvent, TaskResult, FragmentNode, FragmentEdge};
use crate::pb::analysis_orchestrator_server::{AnalysisOrchestrator, AnalysisOrchestratorServer};
use crate::pb::{OrchestrationMessage, WorkerMessage};
use crate::comm_monitor::CommMonitor;

pub struct GrpcServer {
    addr: SocketAddr,
    event_tx: mpsc::Sender<OrchestrationEvent>,
    monitor: Option<Arc<CommMonitor>>,
}

impl GrpcServer {
    pub fn new(port: u16, event_tx: mpsc::Sender<OrchestrationEvent>) -> Self {
        let addr: SocketAddr = format!("127.0.0.1:{}", port)
            .parse()
            .expect("Invalid address");

        Self { addr, event_tx, monitor: None }
    }

    pub fn with_monitor(mut self, monitor: Arc<CommMonitor>) -> Self {
        self.monitor = Some(monitor);
        self
    }

    pub async fn serve(self) -> Result<(), Box<dyn std::error::Error + Send>> {
        let service = GrpcService::new(self.event_tx, self.monitor);

        log::info!(target: "aunic::grpc", "Starting gRPC server on {}", self.addr);

        Server::builder()
            .add_service(AnalysisOrchestratorServer::new(service))
            .serve(self.addr)
            .await
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send>)?;

        Ok(())
    }
}

struct GrpcService {
    event_tx: mpsc::Sender<OrchestrationEvent>,
    monitor: Option<Arc<CommMonitor>>,
}

impl GrpcService {
    fn new(event_tx: mpsc::Sender<OrchestrationEvent>, monitor: Option<Arc<CommMonitor>>) -> Self {
        Self { event_tx, monitor }
    }
}

#[tonic::async_trait]
impl AnalysisOrchestrator for GrpcService {
    type ConnectWorkerStream = tokio_stream::wrappers::ReceiverStream<Result<OrchestrationMessage, tonic::Status>>;

    async fn connect_worker(
        &self,
        request: tonic::Request<tonic::Streaming<WorkerMessage>>,
    ) -> Result<tonic::Response<Self::ConnectWorkerStream>, tonic::Status> {
        let mut stream = request.into_inner();
        let (tx, rx) = mpsc::channel(32);
        let event_tx = self.event_tx.clone();
        let monitor = self.monitor.clone();
        let tx_clone = tx.clone();

        tokio::spawn(async move {
            let mut worker_id = String::new();

            while let Some(result) = stream.next().await {
                match result {
                    Ok(msg) => {
                        if let Some(ref m) = monitor {
                            m.log_worker_message(&msg.worker_id, &msg);
                        }

                        if worker_id.is_empty() {
                            worker_id = msg.worker_id.clone();
                            let _ = event_tx.send(OrchestrationEvent::WorkerConnected {
                                worker_id: worker_id.clone(),
                                channel: tx_clone.clone(),
                            }).await;
                        }

                        if let Some(payload) = msg.payload {
                            use crate::pb::worker_message::Payload;
                            match payload {
                                Payload::Ready(_) => {
                                    let _ = event_tx.send(OrchestrationEvent::WorkerReady {
                                        worker_id: worker_id.clone()
                                    }).await;
                                }
                                Payload::Completed(completed) => {
                                    let result = if completed.success {
                                        TaskResult::Success(completed.simple_text)
                                    } else {
                                        TaskResult::Error(if completed.error_message.is_empty() {
                                            "unknown error".to_string()
                                        } else {
                                            completed.error_message
                                        })
                                    };
                                    let _ = event_tx.send(OrchestrationEvent::TaskCompleted {
                                        worker_id: worker_id.clone(),
                                        trace_id: completed.trace_id,
                                        result,
                                    }).await;
                                }
                                Payload::Fragment(fragment) => {
                                    let nodes: Vec<FragmentNode> = fragment.nodes.into_iter().map(|n| FragmentNode {
                                        id: n.id,
                                        node_type: n.node_type,
                                        attributes: n.attributes.into_iter().collect(),
                                    }).collect();

                                    let edges: Vec<FragmentEdge> = fragment.edges.into_iter().map(|e| FragmentEdge {
                                        from: e.from,
                                        to: e.to,
                                        relation: e.relation,
                                        confidence: e.confidence,
                                        attributes: e.attributes.into_iter().collect(),
                                    }).collect();

                                    let _ = event_tx.send(OrchestrationEvent::GraphFragmentReceived {
                                        worker_id: worker_id.clone(),
                                        trace_id: fragment.trace_id,
                                        nodes,
                                        edges,
                                    }).await;
                                }
                                Payload::Yield(yield_msg) => {
                                    let _ = event_tx.send(OrchestrationEvent::TaskYield {
                                        worker_id: worker_id.clone(),
                                        trace_id: yield_msg.trace_id,
                                        yield_reason: yield_msg.yield_reason,
                                    }).await;
                                }
                                Payload::Log(log) => {
                                    log::info!(target: "aunic::worker", "[{}] {}", worker_id, log.message);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::error!(target: "aunic::grpc", "Error from worker: {}", e);
                        break;
                    }
                }
            }
        });

        let monitor_clone = self.monitor.clone();
        let wrapped_tx = WrappedSender {
            inner: tx,
            monitor: monitor_clone,
            worker_id: String::new(),
        };

        Ok(tonic::Response::new(tokio_stream::wrappers::ReceiverStream::new(rx)))
    }
}

struct WrappedSender {
    inner: mpsc::Sender<Result<OrchestrationMessage, tonic::Status>>,
    monitor: Option<Arc<CommMonitor>>,
    worker_id: String,
}

impl WrappedSender {
    async fn send(&mut self, msg: Result<OrchestrationMessage, tonic::Status>) -> Result<(), mpsc::error::SendError<Result<OrchestrationMessage, tonic::Status>>> {
        if let Ok(ref m) = msg {
            if let Some(ref monitor) = self.monitor {
                monitor.log_orchestration_message(&self.worker_id, m);
            }
        }
        self.inner.send(msg).await
    }
}