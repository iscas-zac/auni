mod grpc_server;
pub mod logger;
pub mod worker_manager;
pub mod orchestrator;
pub mod lsp_server;

pub use grpc_server::GrpcServer;
pub use logger::init_logger;
pub use worker_manager::{WorkerManager, ToolConfig, InteractionConfig, WorkerInfo, WorkerStatus};
pub use orchestrator::{Orchestrator, OrchestrationEvent, GlobalBlackboard, OutboundEvent};
pub use lsp_server::LspServer;
pub use lsp_server::ActionContext;

pub mod pb {
    include!("pb/aunic.rs");
}