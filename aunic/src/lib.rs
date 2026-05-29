mod grpc_server;
pub mod logger;
pub mod perf;
pub mod worker_manager;
pub mod orchestrator;
pub mod lsp_server;
pub mod location;
pub mod rust_analyzer;
pub mod cross_function_analyzer;
pub mod multi_file_analyzer;
pub mod graph;
pub mod treesitter;
pub mod analysis_task;
pub mod executor;
pub mod cfg_builder;

pub use grpc_server::GrpcServer;
pub use logger::init_logger;
pub use worker_manager::{WorkerManager, ToolConfig, InteractionConfig, WorkerInfo, WorkerStatus, InternalTaskConfig, ToolMode};
pub use orchestrator::{Orchestrator, OrchestrationEvent, GlobalBlackboard, OutboundEvent, GraphQueryType, GraphQueryResult, TaskResult, FragmentNode, FragmentEdge};
pub use lsp_server::LspServer;
pub use lsp_server::ActionContext;
pub use lsp_server::NotificationSender;
pub use lsp_server::{ToolDescriptor, ToolType, InteractionDescriptor, TaskInfo};
pub use location::{FileId, FilePosition, TextRange, TextPosition, LocationBuilder};
pub use rust_analyzer::{RustFunctionParser, FunctionInfo, FunctionParameter, parse_function, parse_all_functions, parse_function_by_name};
pub use cross_function_analyzer::{CrossFunctionAnalyzer, FunctionAnalysis, AliasInfo, analyze_cross_function};
pub use multi_file_analyzer::{MultiFileAnalyzer, VariableId, VariableOccurrence, FileSymbolInfo, FunctionSymbolInfo, VariableInfo};
pub use graph::{Graph, Node, NodeId, NodeType, Edge, EdgeId, Relation, Confidence, Provenance, RichPath, CycleAnchor};
pub use cfg_builder::{CCfgBuilder, JavaCfgBuilder, BasicBlock, FunctionCfg, Instruction, InstructionKind, Terminator, CfgBuilderContext};
pub use treesitter::{JavaSourceAnalyzer, JavaMethodInfo, JavaClassInfo, JavaFieldInfo, SourceAnalyzer, JavaSourceAnalysisTask, CppSourceAnalyzer, CFunctionInfo, CClassInfo, CppSourceAnalysisTask};
pub use analysis_task::{AnalysisTask, AnalysisResult, NodeIndex, NodeMatcher, DefaultNodeMatcher, AnalysisTaskRunner, AnalysisTaskConfig, TaskType, NodeMatchResult, MatchConfidence, load_task_config_from_toml};
pub use executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput, ExecutorTaskConfig,
    TaskContext, CheckResult, DataDescriptor, DataType,
    ExecutorRegistry, ExecutionDag, run_dag,
    JavaExecutor, CppExecutor, JniLinkerExecutor, GraphSearchExecutor, ExternalToolExecutor,
    CfgExecutor, CfgPathExecutor, CfgFeasibilityExecutor,
    EnvironmentConfig, ResolvedEnvironment,
    ExecutorConfig, load_executors_from_toml,
};

pub mod pb {
    include!("pb/aunic.rs");
}
