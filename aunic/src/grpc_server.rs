use std::net::SocketAddr;

use tonic::transport::Server;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;

use crate::orchestrator::OrchestrationEvent;
use crate::pb::analysis_orchestrator_server::{AnalysisOrchestrator, AnalysisOrchestratorServer};
use crate::pb::{OrchestrationMessage, WorkerMessage};

pub struct GrpcServer {
    addr: SocketAddr,
    event_tx: mpsc::Sender<OrchestrationEvent>,
}

impl GrpcServer {
    pub fn new(port: u16, event_tx: mpsc::Sender<OrchestrationEvent>) -> Self {
        let addr: SocketAddr = format!("127.0.0.1:{}", port)
            .parse()
            .expect("Invalid address");
        
        Self { addr, event_tx }
    }

    pub async fn serve(self) -> Result<(), Box<dyn std::error::Error + Send>> {
        let service = GrpcService::new(self.event_tx);
        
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
}

impl GrpcService {
    fn new(event_tx: mpsc::Sender<OrchestrationEvent>) -> Self {
        Self { event_tx }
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
        
        tokio::spawn(async move {
            let mut worker_id = String::new();
            
            while let Some(result) = stream.next().await {
                match result {
                    Ok(msg) => {
                        if worker_id.is_empty() {
                            worker_id = msg.worker_id.clone();
                            let _ = event_tx.send(OrchestrationEvent::WorkerConnected { 
                                worker_id: worker_id.clone(),
                                channel: tx.clone(),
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
                                    let result = completed.analyzed_function;
                                    let parts: Vec<&str> = result.rsplitn(2, ':').collect();
                                    let (trace_id, result_str) = if parts.len() == 2 {
                                        (parts[1].to_string(), parts[0].to_string())
                                    } else {
                                        (result.clone(), result.clone())
                                    };
                                    
                                    let _ = event_tx.send(OrchestrationEvent::TaskCompleted { 
                                        worker_id: worker_id.clone(), 
                                        trace_id,
                                        result: result_str,
                                    }).await;
                                }
                                Payload::Yield(yield_msg) => {
                                    let _ = event_tx.send(OrchestrationEvent::TaskYield { 
                                        worker_id: worker_id.clone(), 
                                        trace_id: yield_msg.current_function,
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
        
        Ok(tonic::Response::new(tokio_stream::wrappers::ReceiverStream::new(rx)))
    }
}
