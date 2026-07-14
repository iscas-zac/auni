mod grpc_server;
pub mod logger;
pub mod perf;
pub mod worker_manager;
pub mod orchestrator;
pub mod lsp_server;
pub mod comm_monitor;
pub mod location;
pub mod rust_analyzer;
pub mod cross_function_analyzer;
pub mod multi_file_analyzer;
pub mod graph;
pub mod analysis_task;
pub mod executor;
pub mod cache;
pub mod merge_strategy;

pub use grpc_server::GrpcServer;
pub use logger::init_logger;
pub use comm_monitor::CommMonitor;
pub use worker_manager::{WorkerManager, ToolConfig, InteractionConfig, WorkerInfo, WorkerStatus, InternalTaskConfig, ToolMode};
pub use orchestrator::{Orchestrator, OrchestrationEvent, GlobalBlackboard, OutboundEvent, GraphQueryType, GraphQueryResult, TaskResult, FragmentNode, FragmentEdge, NodeSpec, EdgeSpec};
pub use lsp_server::LspServer;
pub use lsp_server::ActionContext;
pub use lsp_server::NotificationSender;
pub use lsp_server::{ToolDescriptor, ToolType, InteractionDescriptor, TaskInfo};
pub use location::{FileId, FilePosition, TextRange, TextPosition, LocationBuilder};
pub use rust_analyzer::{RustFunctionParser, FunctionInfo, FunctionParameter, parse_function, parse_all_functions, parse_function_by_name};
pub use cross_function_analyzer::{CrossFunctionAnalyzer, FunctionAnalysis, AliasInfo, analyze_cross_function};
pub use multi_file_analyzer::{MultiFileAnalyzer, VariableId, VariableOccurrence, FileSymbolInfo, FunctionSymbolInfo, VariableInfo};
pub use graph::{Graph, Node, NodeId, NodeType, Edge, EdgeId, Relation, Confidence, Provenance, RichPath, CycleAnchor};
pub use cache::{GraphCache, CacheConfig, CacheStats, TaskResultRecord, TaskInput, TaskConfig, UpstreamRef, detect_circular_dynamic_deps, compute_output_hash};
pub use analysis_task::{AnalysisTask, AnalysisResult, NodeIndex, NodeMatcher, DefaultNodeMatcher, AnalysisTaskRunner, AnalysisTaskConfig, TaskType, NodeMatchResult, MatchConfidence, load_task_config_from_toml};
pub use executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput, ExecutorTaskConfig,
    TaskContext, CheckResult, DataDescriptor, DataType,
    ExecutorRegistry, ExecutionDag, run_dag,
    EnvironmentConfig, ResolvedEnvironment,
    build_provenance, file_hash, git_commit,
};

pub mod pb {
    include!("pb/aunic.rs");
}
