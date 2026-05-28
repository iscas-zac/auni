//! CFG 路径搜索 Executor（组合层）
//!
//! 实现 `Executor` trait，作为编排器可调用的任务执行单元。
//! 内部委托给三个子组件：
//!
//! - [`CfgIntraPath`](super::cfg_intra_path::CfgIntraPath) — 函数内路径操作
//! - [`CfgInterPath`](super::cfg_inter_path::CfgInterPath) — 跨函数路径搜索
//! - [`CfgJniResolver`](super::cfg_jni_resolver::CfgJniResolver) — 跨语言解析
//!
//! # 典型用法
//!
//! ```ignore
//! // 直接使用 Executor API
//! let executor = CfgPathExecutor::new("cfg_path", "1.0")
//!     .with_timeout(10000)
//!     .with_max_call_depth(6);
//!
//! // 或直接调用公共方法
//! let result = executor.find_cfg_paths(
//!     &blackboard,
//!     "main",          // from: 起始函数
//!     "strcmp",        // to: 目标函数
//!     "shortest",      // strategy: "shortest" (BFS) 或 "all_paths" (DFS)
//! );
//!
//! // result.paths[0].instruction_details 包含按执行顺序排列的指令：
//! //   [J] i0_assign: PathAnalyzer analyzer = new PathAnalyzer()
//! //   [J] i8_call:   processWithFallback
//! //   [J] i0_call:   dispatchCommand
//! //   [C] i0_assign: const char *command = ...
//! //   [C] i2_call:   strcmp
//! ```

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use crate::graph::NodeId;
use crate::orchestrator::GlobalBlackboard;

use super::cfg_intra_path::{CfgIntraPath, InstructionInfo};
use super::cfg_inter_path::{
    CfgInterPath, CfgPath, CfgPathResult, CallStackEntry, SearchState,
};
use super::cfg_jni_resolver::CfgJniResolver;

const DEFAULT_TIMEOUT_MS: u64 = 5000;
const DEFAULT_MAX_PATHS: usize = 100;
const DEFAULT_MAX_DEPTH: usize = 64;
const DEFAULT_MAX_CALL_DEPTH: usize = 4;

pub use super::cfg_intra_path::InstructionInfo as CfgInstructionInfo;
pub use super::cfg_inter_path::{
    CfgPath as CfgPathData,
    CfgPathResult as CfgPathQueryResult,
    CallStackEntry as CfgCallStackEntry,
    SearchState as CfgSearchState,
};

/// CFG 路径搜索 Executor
///
/// 组合 `CfgIntraPath`、`CfgInterPath`、`CfgJniResolver` 三个子组件，
/// 对外提供 `Executor` trait 接口和 `find_cfg_paths` 公共方法。
///
/// # 参数配置
///
/// | 参数 | 默认值 | 说明 |
/// |------|--------|------|
/// | `timeout_ms` | 5000 | 搜索超时时间（毫秒） |
/// | `max_paths` | 100 | DFS 模式下最多返回的路径数 |
/// | `max_depth` | 64 | 搜索最大深度（BB 步数） |
/// | `max_call_depth` | 4 | 最大函数调用嵌套深度 |
pub struct CfgPathExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    timeout_ms: u64,
    max_paths: usize,
    max_depth: usize,
    max_call_depth: usize,
    inter: CfgInterPath,
}

impl CfgPathExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "cfg_path_search".to_string(),
            inputs: vec![
                DataDescriptor::new("cfg_nodes", DataType::GraphNodes {
                    node_types: vec!["basic_block".to_string(), "instruction".to_string()],
                }),
                DataDescriptor::new("cfg_edges", DataType::GraphEdges {
                    relations: vec!["control_flow".to_string(), "calls".to_string()],
                }),
            ],
            outputs: vec![
                DataDescriptor::new("paths", DataType::QueryResult),
            ],
            incremental: false,
            spawn_thread: false,
            environment: crate::executor::EnvironmentConfig::default(),
        };

        let intra = CfgIntraPath::new();
        let jni = CfgJniResolver::new();
        let inter = CfgInterPath::new(
            intra,
            jni,
            DEFAULT_MAX_DEPTH,
            DEFAULT_MAX_PATHS,
            DEFAULT_MAX_CALL_DEPTH,
        );

        Self {
            descriptor,
            state: ExecutorState::Ready,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_paths: DEFAULT_MAX_PATHS,
            max_depth: DEFAULT_MAX_DEPTH,
            max_call_depth: DEFAULT_MAX_CALL_DEPTH,
            inter,
        }
    }

    pub fn with_timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    pub fn with_max_paths(mut self, max: usize) -> Self {
        self.max_paths = max;
        self
    }

    pub fn with_max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    pub fn with_max_call_depth(mut self, depth: usize) -> Self {
        self.max_call_depth = depth;
        self
    }

    /// 查找从 `from` 函数到 `to` 函数的 CFG 路径
    ///
    /// # 输入
    /// - `blackboard`: 全局黑板
    /// - `from`: 起始函数名前缀（如 "main"）
    /// - `to`: 目标函数名前缀（如 "strcmp"、"dispatchCommand"）
    /// - `strategy`: 搜索策略，"shortest"（BFS，返回最短路径）或 "all_paths"（DFS，返回所有路径）
    ///
    /// # 输出
    ///
    /// ```ignore
    /// CfgPathResult {
    ///     from_function: "main",
    ///     to_function: "strcmp",
    ///     strategy: "shortest",
    ///     paths: [CfgPath {
    ///         bb_sequence: ["main__BB0", "processWithFallback__BB0", "dispatchCommand__BB0"],
    ///         instructions: ["main__BB0__i0_assign", ..., "dispatchCommand__BB0__i2_call"],
    ///         instruction_details: [
    ///             InstructionInfo { kind: "assign", text: "PathAnalyzer analyzer = ...", ... },
    ///             InstructionInfo { kind: "call", text: "processWithFallback", ... },
    ///             InstructionInfo { kind: "call", text: "dispatchCommand", ... },
    ///             InstructionInfo { kind: "assign", text: "const char *command = ...", ... },
    ///             InstructionInfo { kind: "call", text: "strcmp", ... },
    ///         ],
    ///         ...
    ///     }],
    ///     timed_out: false,
    ///     explored_nodes: 8,
    /// }
    /// ```
    pub fn find_cfg_paths(
        &self,
        blackboard: &GlobalBlackboard,
        from: &str,
        to: &str,
        strategy: &str,
    ) -> CfgPathResult {
        self.find_interprocedural_cfg_paths(blackboard, from, to, strategy)
    }

    /// 跨函数 CFG 路径搜索的完整实现
    ///
    /// 1. 解析起始函数和目标函数的入口 BB
    /// 2. 构造初始搜索状态
    /// 3. 根据 strategy 选择 BFS 或 DFS 搜索
    pub fn find_interprocedural_cfg_paths(
        &self,
        blackboard: &GlobalBlackboard,
        from: &str,
        to: &str,
        strategy: &str,
    ) -> CfgPathResult {
        let deadline = Instant::now() + Duration::from_millis(self.timeout_ms);
        let graph = blackboard.graph();

        let entry_bb = match self.inter.find_func_first_bb(blackboard, from) {
            Some(id) => id,
            None => {
                return CfgPathResult {
                    from_function: from.to_string(),
                    to_function: to.to_string(),
                    strategy: strategy.to_string(),
                    paths: Vec::new(),
                    timed_out: false,
                    explored_nodes: 0,
                };
            }
        };

        let target_id = blackboard.find_node_id_by_prefix(to);
        let target_name = target_id
            .and_then(|id| graph.get_node(id).map(|n| n.name.clone()))
            .unwrap_or_else(|| to.to_string());
        let target_short = target_name.split('(').next().unwrap_or(to);

        let target_func_entry_bb = self.inter.find_func_first_bb(blackboard, to);

        let intra = self.inter.intra();
        let start_label = graph.get_node(entry_bb)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        let start_instrs = intra.collect_bb_instructions(graph, entry_bb);
        let start_details = intra.collect_bb_instruction_details(graph, entry_bb);

        let mut initial_visited = HashSet::new();
        initial_visited.insert(entry_bb);

        let initial_state = SearchState {
            current_bb: entry_bb,
            call_stack: Vec::new(),
            bb_path: vec![start_label],
            instructions: start_instrs,
            instruction_details: start_details,
            depth: 0,
            visited_in_func: initial_visited,
        };

        match strategy {
            "shortest" => self.inter.interprocedural_bfs(graph, blackboard, initial_state, target_short, target_func_entry_bb, deadline, from, to),
            "all_paths" => self.inter.interprocedural_dfs(graph, blackboard, initial_state, target_short, target_func_entry_bb, deadline, from, to),
            _ => self.inter.interprocedural_bfs(graph, blackboard, initial_state, target_short, target_func_entry_bb, deadline, from, to),
        }
    }
}

impl Executor for CfgPathExecutor {
    fn descriptor(&self) -> &ExecutorDescriptor {
        &self.descriptor
    }

    fn state(&self) -> &ExecutorState {
        &self.state
    }

    fn check(&mut self, _context: &TaskContext) -> CheckResult {
        self.state = ExecutorState::CheckingCache;
        self.state = ExecutorState::Ready;
        CheckResult::CacheMiss
    }

    /// 执行 CFG 路径搜索任务
    ///
    /// 从 `context.task_config.params` 读取参数：
    /// - `from`: 起始函数名（必填）
    /// - `to`: 目标函数名（必填）
    /// - `strategy`: 搜索策略（可选，默认 "shortest"）
    /// - `timeout_ms`: 超时时间（可选，覆盖默认值）
    ///
    /// 输出 artifacts 包含：
    /// - `from` / `to` / `strategy`: 查询参数
    /// - `path_count`: 找到的路径数
    /// - `explored_nodes` / `timed_out`: 搜索统计
    /// - `shortest_path` / `shortest_path_length`: 最短路径信息
    /// - `instructions`: 最短路径的指令序列（分号分隔）
    /// - `path_0` ~ `path_9`: 前 10 条路径的 BB 序列
    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String> {
        self.state = ExecutorState::Running;

        let from = context.task_config.params.get("from").cloned().unwrap_or_default();
        let to = context.task_config.params.get("to").cloned().unwrap_or_default();
        let strategy = context.task_config.params.get("strategy").cloned()
            .unwrap_or_else(|| "shortest".to_string());

        if from.is_empty() || to.is_empty() {
            self.state = ExecutorState::Failed("Missing 'from' or 'to' parameter".to_string());
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                "CfgPathExecutor requires 'from' and 'to' parameters",
            ));
        }

        let timeout_str = context.task_config.params.get("timeout_ms").cloned();
        let saved_timeout = self.timeout_ms;
        if let Some(ref ts) = timeout_str {
            if let Ok(ms) = ts.parse::<u64>() {
                self.timeout_ms = ms;
            }
        }

        let command = format!("cfg-path: {} --{}--> {} [timeout={}ms]", from, strategy, to, self.timeout_ms);

        let result = self.find_interprocedural_cfg_paths(&context.blackboard, &from, &to, &strategy);

        self.timeout_ms = saved_timeout;

        let mut artifacts = HashMap::new();
        artifacts.insert("from".to_string(), from);
        artifacts.insert("to".to_string(), to);
        artifacts.insert("strategy".to_string(), strategy.clone());
        artifacts.insert("path_count".to_string(), result.paths.len().to_string());
        artifacts.insert("explored_nodes".to_string(), result.explored_nodes.to_string());
        artifacts.insert("timed_out".to_string(), result.timed_out.to_string());

        if let Some(first_path) = result.paths.first() {
            artifacts.insert("shortest_path".to_string(), first_path.bb_sequence.join(" -> "));
            artifacts.insert("shortest_path_length".to_string(), first_path.bb_sequence.len().to_string());
            if !first_path.instructions.is_empty() {
                artifacts.insert("instructions".to_string(), first_path.instructions.join(" ; "));
            }
        }

        for (i, path) in result.paths.iter().enumerate() {
            if i >= 10 { break; }
            artifacts.insert(format!("path_{}", i), path.bb_sequence.join(" -> "));
        }

        let prov = build_provenance(
            &self.descriptor.name,
            &self.descriptor.version,
            &self.descriptor.executor_type,
            &command,
            None,
            &context.dependency_provenances,
        );

        self.state = ExecutorState::Completed;
        Ok(ExecutorOutput {
            task_name: context.task_config.name.clone(),
            success: true,
            nodes_added: 0,
            edges_added: 0,
            error: None,
            artifacts,
            provenance: Some(prov),
        })
    }

    fn reset(&mut self) {
        self.state = ExecutorState::Ready;
    }

    fn set_incremental(&mut self, incremental: bool) {
        self.descriptor.incremental = incremental;
    }

    fn set_spawn_thread(&mut self, spawn_thread: bool) {
        self.descriptor.spawn_thread = spawn_thread;
    }

    fn set_environment(&mut self, env: crate::executor::EnvironmentConfig) {
        self.descriptor.environment = env;
    }

    fn set_inputs(&mut self, inputs: Vec<crate::executor::DataDescriptor>) {
        self.descriptor.inputs = inputs;
    }

    fn set_outputs(&mut self, outputs: Vec<crate::executor::DataDescriptor>) {
        self.descriptor.outputs = outputs;
    }
}
