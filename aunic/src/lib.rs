mod grpc_server;
pub mod logger;
pub mod worker_manager;
pub mod orchestrator;
pub mod lsp_server;
pub mod location;
pub mod rust_analyzer;

pub use grpc_server::GrpcServer;
pub use logger::init_logger;
pub use worker_manager::{WorkerManager, ToolConfig, InteractionConfig, WorkerInfo, WorkerStatus};
pub use orchestrator::{Orchestrator, OrchestrationEvent, GlobalBlackboard, OutboundEvent};
pub use lsp_server::LspServer;
pub use lsp_server::ActionContext;
pub use location::{FileId, FilePosition, TextRange, TextPosition, LocationBuilder};
pub use rust_analyzer::{RustFunctionParser, FunctionInfo, FunctionParameter, parse_function, parse_all_functions, parse_function_by_name};

pub mod pb {
    include!("pb/aunic.rs");
}