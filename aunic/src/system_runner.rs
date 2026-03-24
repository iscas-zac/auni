use std::thread::{self, JoinHandle};

use crate::orchestrator::Orchestrator;
use crate::grpc_server::GrpcServer;

pub struct SystemRunner {
    orchestrator_handle: Option<JoinHandle<()>>,
    grpc_handle: Option<JoinHandle<()>>,
}

impl SystemRunner {
    pub fn start_it_in_background(orchestrator: Orchestrator, grpc_server: GrpcServer) -> Self {
        let orchestrator_handle = Some(thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                orchestrator.run().await;
            });
        }));
        
        let grpc_handle = Some(thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                if let Err(e) = grpc_server.serve().await {
                    log::error!(target: "aunic::grpc", "gRPC server error: {}", e);
                }
            });
        }));
        
        Self {
            orchestrator_handle,
            grpc_handle,
        }
    }
}

impl Drop for SystemRunner {
    fn drop(&mut self) {
        if let Some(handle) = self.orchestrator_handle.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.grpc_handle.take() {
            let _ = handle.join();
        }
    }
}
