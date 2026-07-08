//! 跨函数 CFG 路径组件
//!
//! 在函数内路径（`CfgIntraPath`）和跨语言解析（`CfgJniResolver`）的基础上，
//! 实现跨函数的过程间控制流路径搜索。核心能力包括：
//!
//! - 调用栈管理：进入被调函数时压栈，返回时弹栈
//! - 指令顺序保证：在调用点分割指令，被调函数的指令插入到调用指令之后
//! - BFS（最短路径）和 DFS（所有路径）两种搜索策略
//!
//! # 典型用法
//!
//! ```ignore
//! let intra = CfgIntraPath::new();
//! let jni = CfgJniResolver::new();
//! let inter = CfgInterPath::new(intra, jni, 64, 100, 4);
//!
//! // 查找 main → strcmp 的最短跨函数路径
//! let result: CfgPathResult = inter.interprocedural_bfs(
//!     graph, blackboard, initial_state,
//!     "strcmp",               // 目标函数短名
//!     Some(strcmp_entry_bb),  // 目标函数入口 BB
//!     deadline,
//!     "main", "strcmp",
//! );
//!
//! // result.paths[0].instruction_details 包含按执行顺序排列的指令序列：
//! //   [J] i0_assign: PathAnalyzer analyzer = new PathAnalyzer()
//! //   [J] i1_assign: int[] testData = { 5, -3, 10, 0, 42 }
//! //   [J] i8_call:   processWithFallback
//! //   [J] i0_call:   dispatchCommand          ← processWithFallback 内
//! //   [C] i0_assign: const char *command = ... ← dispatchCommand (C JNI) 内
//! //   [C] i2_call:   strcmp                    ← 到达目标
//! ```

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use aunic::graph::{Graph, NodeId};
use aunic::orchestrator::GlobalBlackboard;

use super::cfg_intra_path::{CfgIntraPath, InstructionInfo};
use super::cfg_jni_resolver::CfgJniResolver;

/// 调用栈条目：记录从哪个 BB 发起调用、返回后应跳转到哪些 BB、
/// 以及调用指令之后尚未输出的指令
///
/// # 示例
///
/// 当搜索到 `main` 中调用 `processWithFallback` 时：
/// ```ignore
/// CallStackEntry {
///     caller_bb: NodeId(3),           // main__BB0
///     return_bbs: [NodeId(4)],        // main__BB1 (调用返回后的后继 BB)
///     post_call_details: [            // i8_call 之后的指令
///         InstructionInfo { id: "main__BB0__i9_assign", kind: "assign", text: "int fallback = ...", ... }
///     ],
///     post_call_instrs: ["main__BB0__i9_assign"],
/// }
/// ```
#[derive(Debug, Clone)]
pub struct CallStackEntry {
    pub caller_bb: NodeId,
    pub return_bbs: Vec<NodeId>,
    pub post_call_details: Vec<InstructionInfo>,
    pub post_call_instrs: Vec<String>,
}

/// 搜索状态：BFS/DFS 搜索中每个节点的完整状态
///
/// 包含当前所在 BB、调用栈、已收集的指令序列、已访问的 BB 集合等。
/// 每次状态展开会克隆整个状态，产生多个后继状态。
///
/// # 示例
///
/// 搜索从 `main` 进入 `processWithFallback` 后的状态：
/// ```ignore
/// SearchState {
///     current_bb: NodeId(20),          // processWithFallback__BB0
///     call_stack: [CallStackEntry {     // 1 层调用
///         caller_bb: NodeId(3),         // main__BB0
///         return_bbs: [NodeId(4)],
///         post_call_details: [...],     // main__BB0 中 i8_call 之后的指令
///         post_call_instrs: [...],
///     }],
///     bb_path: ["main__BB0", "processWithFallback__BB0"],
///     instructions: ["main__BB0__i0_assign", ..., "main__BB0__i8_call",
///                    "processWithFallback__BB0__i0_call"],
///     instruction_details: [InstructionInfo { ... }, ...],
///     depth: 1,
///     visited_in_func: {NodeId(20)},    // processWithFallback 内已访问的 BB
/// }
/// ```
#[derive(Debug, Clone)]
pub struct SearchState {
    pub current_bb: NodeId,
    pub call_stack: Vec<CallStackEntry>,
    pub bb_path: Vec<String>,
    pub instructions: Vec<String>,
    pub instruction_details: Vec<InstructionInfo>,
    pub depth: usize,
    pub visited_in_func: HashSet<NodeId>,
}

/// 单条 CFG 路径的结果
///
/// # 示例
///
/// ```ignore
/// CfgPath {
///     bb_sequence: ["main__BB0", "processWithFallback__BB0", "dispatchCommand__BB0"],
///     instructions: ["main__BB0__i0_assign", ..., "dispatchCommand__BB0__i2_call"],
///     instruction_details: [InstructionInfo { ... }, ...],
///     branch_decisions: [],      // 预留：记录分支决策
///     loop_iterations: [],       // 预留：记录循环迭代次数
/// }
/// ```
#[derive(Debug, Clone)]
pub struct CfgPath {
    pub bb_sequence: Vec<String>,
    pub instructions: Vec<String>,
    pub instruction_details: Vec<InstructionInfo>,
    pub branch_decisions: Vec<(String, bool)>,
    pub loop_iterations: Vec<(String, usize)>,
}

/// 跨函数 CFG 路径搜索的完整结果
///
/// # 示例
///
/// 查询 `main --interprocedural--> strcmp` 的结果：
/// ```ignore
/// CfgPathResult {
///     from_function: "main",
///     to_function: "strcmp",
///     strategy: "shortest",
///     paths: [CfgPath { ... }],   // 1 条最短路径
///     timed_out: false,
///     explored_nodes: 8,
/// }
/// ```
#[derive(Debug, Clone)]
pub struct CfgPathResult {
    pub from_function: String,
    pub to_function: String,
    pub strategy: String,
    pub paths: Vec<CfgPath>,
    pub timed_out: bool,
    pub explored_nodes: usize,
}

/// 跨函数 CFG 路径搜索引擎
///
/// 组合 `CfgIntraPath`（函数内操作）和 `CfgJniResolver`（跨语言解析），
/// 提供完整的跨函数、跨语言路径搜索能力。
///
/// # 搜索策略
///
/// - **BFS**（`interprocedural_bfs`）：找到最短路径后立即返回
/// - **DFS**（`interprocedural_dfs`）：找到所有路径（受 `max_paths` 限制）
///
/// # 状态展开的三种情况
///
/// 1. **函数内后继**：沿 `control_flow` 边前进到同函数的下一个 BB
/// 2. **函数调用**：在调用点分割指令，压入调用栈，跳转到被调函数入口 BB
/// 3. **函数返回**：弹出调用栈，恢复调用后的指令，跳转到返回后继 BB
pub struct CfgInterPath {
    intra: CfgIntraPath,
    jni: CfgJniResolver,
    max_depth: usize,
    max_paths: usize,
    max_call_depth: usize,
}

impl CfgInterPath {
    pub fn new(
        intra: CfgIntraPath,
        jni: CfgJniResolver,
        max_depth: usize,
        max_paths: usize,
        max_call_depth: usize,
    ) -> Self {
        Self {
            intra,
            jni,
            max_depth,
            max_paths,
            max_call_depth,
        }
    }

    pub fn intra(&self) -> &CfgIntraPath {
        &self.intra
    }

    pub fn jni(&self) -> &CfgJniResolver {
        &self.jni
    }

    pub fn find_func_first_bb(&self, blackboard: &GlobalBlackboard, func_prefix: &str) -> Option<NodeId> {
        self.jni.find_func_first_bb(blackboard, func_prefix)
    }

    /// 判断搜索是否到达目标
    ///
    /// 两种判定方式：
    /// 1. 当前 BB 就是目标函数的入口 BB
    /// 2. 当前 BB 内有调用指令，其 calls 目标的名称匹配目标
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `state`: 当前搜索状态
    /// - `target_short`: 目标函数短名（如 "strcmp"、"dispatchCommand"）
    /// - `target_func_entry_bb`: 目标函数入口 BB（可选）
    ///
    /// # 示例
    ///
    /// 搜索 `main → strcmp` 时，当状态到达包含 `strcmp(...)` 调用的 BB：
    /// ```ignore
    /// is_target_reached(graph, &state, "strcmp", Some(strcmp_entry_bb))
    /// // → true  (因为 BB 内有 calls-->strcmp 的边)
    /// ```
    pub fn is_target_reached(
        &self,
        graph: &Graph,
        state: &SearchState,
        target_short: &str,
        target_func_entry_bb: Option<NodeId>,
    ) -> bool {
        if let Some(target_entry) = target_func_entry_bb {
            if state.current_bb == target_entry {
                return true;
            }
            return false;
        }

        for edge in graph.outgoing_edges(state.current_bb) {
            if edge.relation == aunic::graph::Relation::contains() {
                if let Some(instr_node) = graph.get_node(edge.to) {
                    if instr_node.node_type.as_str() == "instruction" {
                        let kind = instr_node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                        if kind == "call" {
                            for call_edge in graph.outgoing_edges(edge.to) {
                                if call_edge.relation == aunic::graph::Relation::calls() {
                                    if let Some(called) = graph.get_node(call_edge.to) {
                                        let called_short = called.attributes.get("short_name")
                                            .map(|s| s.as_str())
                                            .unwrap_or_else(|| called.name.split('(').next().unwrap_or(&called.name));
                                        if called_short == target_short || called.name.starts_with(target_short) {
                                            return true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        false
    }

    /// 展开一个搜索状态，产生所有可能的后继状态
    ///
    /// 三种展开方式（按优先级）：
    ///
    /// 1. **函数内后继**：沿 control_flow 边前进
    ///    - 跳过已访问的 BB（防止函数内环路）
    ///    - 收集新 BB 的指令并追加到指令序列
    ///
    /// 2. **函数调用**：在调用指令处进入被调函数
    ///    - 在调用指令处分割当前指令序列（pre/post）
    ///    - 压入 CallStackEntry（保存返回地址和 post 指令）
    ///    - 重置 visited_in_func，跳转到被调函数入口 BB
    ///    - 追加被调函数入口 BB 的指令
    ///
    /// 3. **函数返回**：从返回 BB 弹出调用栈
    ///    - 恢复 post_call 指令到指令序列
    ///    - 恢复调用者的 visited_in_func
    ///    - 跳转到返回后继 BB
    ///
    /// # 示例
    ///
    /// 当前状态在 `main__BB0`，其中有 `i8_call: processWithFallback`：
    /// ```ignore
    /// expand_state(graph, blackboard, &state)
    /// // 返回 3 个后继状态：
    /// //   1. 沿 CF 边到 main__BB1（函数内后继）
    /// //   2. 进入 processWithFallback__BB0（函数调用）
    /// //   3. (如果 main__BB0 是返回块) 返回到上层调用者
    /// ```
    fn expand_state(
        &self,
        graph: &Graph,
        blackboard: &GlobalBlackboard,
        state: &SearchState,
    ) -> Vec<SearchState> {
        let mut successors = Vec::new();

        let cf_succs = self.intra.get_cf_successors(graph, state.current_bb);

        for next_bb in &cf_succs {
            if state.visited_in_func.contains(next_bb) {
                continue;
            }
            let mut new_state = state.clone();
            new_state.visited_in_func.insert(*next_bb);
            new_state.current_bb = *next_bb;
            let label = graph.get_node(*next_bb)
                .map(|n| n.name.clone())
                .unwrap_or_default();
            new_state.bb_path.push(label);
            let instrs = self.intra.collect_bb_instructions(graph, *next_bb);
            new_state.instructions.extend(instrs);
            let details = self.intra.collect_bb_instruction_details(graph, *next_bb);
            new_state.instruction_details.extend(details);
            new_state.depth += 1;
            successors.push(new_state);
        }

        if state.call_stack.len() < self.max_call_depth {
            let call_targets = self.jni.find_call_targets_from_bb(graph, state.current_bb);
            for (call_instr_id, called_node_id) in call_targets {
                if let Some(entry_bb) = self.jni.resolve_entry_bb_from_node(graph, called_node_id) {
                    let return_bbs: Vec<NodeId> = cf_succs.clone();
                    if return_bbs.is_empty() && !self.intra.is_return_bb(graph, state.current_bb) {
                        continue;
                    }

                    let call_instr_name = graph.get_node(call_instr_id)
                        .map(|n| n.name.clone())
                        .unwrap_or_default();

                    let (pre_details, pre_instrs, post_details, post_instrs) =
                        self.intra.split_instructions_at_call(
                            &state.instruction_details,
                            &state.instructions,
                            &call_instr_name,
                        );

                    let mut new_state = state.clone();
                    new_state.instruction_details = pre_details;
                    new_state.instructions = pre_instrs;
                    new_state.call_stack.push(CallStackEntry {
                        caller_bb: state.current_bb,
                        return_bbs,
                        post_call_details: post_details,
                        post_call_instrs: post_instrs,
                    });
                    new_state.visited_in_func = HashSet::new();
                    new_state.visited_in_func.insert(entry_bb);
                    new_state.current_bb = entry_bb;
                    let label = graph.get_node(entry_bb)
                        .map(|n| n.name.clone())
                        .unwrap_or_default();
                    new_state.bb_path.push(label);
                    let instrs = self.intra.collect_bb_instructions(graph, entry_bb);
                    new_state.instructions.extend(instrs);
                    let details = self.intra.collect_bb_instruction_details(graph, entry_bb);
                    new_state.instruction_details.extend(details);
                    new_state.depth += 1;
                    successors.push(new_state);
                }
            }
        }

        if cf_succs.is_empty() || self.intra.is_return_bb(graph, state.current_bb) {
            if let Some(return_entry) = state.call_stack.last() {
                for return_bb in &return_entry.return_bbs {
                    let mut new_state = state.clone();
                    let caller_stack = new_state.call_stack.pop().unwrap();

                    new_state.instruction_details.extend(caller_stack.post_call_details);
                    new_state.instructions.extend(caller_stack.post_call_instrs);

                    let mut caller_visited = HashSet::new();
                    let func_name_prefix = self.intra.extract_func_prefix_from_bb_name(graph, caller_stack.caller_bb);
                    if let Some(ref prefix) = func_name_prefix {
                        for entry in blackboard.node_name_iter() {
                            if entry.key().starts_with(prefix.as_str()) {
                                if let Some(node) = graph.get_node(*entry.value()) {
                                    if node.node_type.as_str() == "basic_block" {
                                        caller_visited.insert(*entry.value());
                                    }
                                }
                            }
                        }
                    }
                    caller_visited.insert(caller_stack.caller_bb);

                    new_state.visited_in_func = caller_visited;
                    if new_state.visited_in_func.contains(return_bb) {
                        continue;
                    }
                    new_state.visited_in_func.insert(*return_bb);
                    new_state.current_bb = *return_bb;
                    let label = graph.get_node(*return_bb)
                        .map(|n| n.name.clone())
                        .unwrap_or_default();
                    new_state.bb_path.push(label);
                    let instrs = self.intra.collect_bb_instructions(graph, *return_bb);
                    new_state.instructions.extend(instrs);
                    let details = self.intra.collect_bb_instruction_details(graph, *return_bb);
                    new_state.instruction_details.extend(details);
                    new_state.depth += 1;
                    successors.push(new_state);
                }
            }
        }

        successors
    }

    /// BFS 搜索最短跨函数 CFG 路径
    ///
    /// 找到第一条从起始状态到目标的路径后立即返回。
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `blackboard`: 全局黑板
    /// - `initial`: 初始搜索状态（已包含起始 BB 的指令）
    /// - `target_short`: 目标函数短名（如 "strcmp"）
    /// - `target_func_entry_bb`: 目标函数入口 BB（可选，用于精确匹配）
    /// - `deadline`: 搜索超时时间
    /// - `from_name` / `to_name`: 用于填充结果的函数名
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
    ///         instruction_details: [
    ///             InstructionInfo { id: "..i0_assign", kind: "assign", text: "PathAnalyzer analyzer = ...", ... },
    ///             InstructionInfo { id: "..i8_call", kind: "call", text: "processWithFallback", ... },
    ///             InstructionInfo { id: "..i0_call", kind: "call", text: "dispatchCommand", ... },
    ///             InstructionInfo { id: "..i0_assign", kind: "assign", text: "const char *command = ...", ... },
    ///             InstructionInfo { id: "..i2_call", kind: "call", text: "strcmp", ... },
    ///         ],
    ///         ...
    ///     }],
    ///     timed_out: false,
    ///     explored_nodes: 8,
    /// }
    /// ```
    pub fn interprocedural_bfs(
        &self,
        graph: &Graph,
        blackboard: &GlobalBlackboard,
        initial: SearchState,
        target_short: &str,
        target_func_entry_bb: Option<NodeId>,
        deadline: Instant,
        from_name: &str,
        to_name: &str,
    ) -> CfgPathResult {
        let mut queue = VecDeque::new();
        queue.push_back(initial);

        let mut explored = 0usize;
        let mut timed_out = false;

        while let Some(state) = queue.pop_front() {
            if Instant::now() >= deadline {
                timed_out = true;
                break;
            }

            explored += 1;

            if self.is_target_reached(graph, &state, target_short, target_func_entry_bb) {
                return CfgPathResult {
                    from_function: from_name.to_string(),
                    to_function: to_name.to_string(),
                    strategy: "shortest".to_string(),
                    paths: vec![CfgPath {
                        bb_sequence: state.bb_path,
                        instructions: state.instructions,
                        instruction_details: state.instruction_details,
                        branch_decisions: Vec::new(),
                        loop_iterations: Vec::new(),
                    }],
                    timed_out: false,
                    explored_nodes: explored,
                };
            }

            if state.depth >= self.max_depth {
                continue;
            }

            for next_state in self.expand_state(graph, blackboard, &state) {
                queue.push_back(next_state);
            }
        }

        CfgPathResult {
            from_function: from_name.to_string(),
            to_function: to_name.to_string(),
            strategy: "shortest".to_string(),
            paths: Vec::new(),
            timed_out,
            explored_nodes: explored,
        }
    }

    /// DFS 搜索所有跨函数 CFG 路径
    ///
    /// 持续搜索直到找到 `max_paths` 条路径或超时。
    ///
    /// # 输入
    /// 与 `interprocedural_bfs` 相同
    ///
    /// # 输出
    ///
    /// ```ignore
    /// CfgPathResult {
    ///     strategy: "all_paths",
    ///     paths: [
    ///         CfgPath { bb_sequence: ["dispatchCommand__BB0"], ... },  // 路径 1: 直接到 strcmp
    ///         CfgPath { bb_sequence: ["dispatchCommand__BB0", "dispatchCommand__BB1"], ... },  // 路径 2: 经过另一个分支
    ///     ],
    ///     ...
    /// }
    /// ```
    pub fn interprocedural_dfs(
        &self,
        graph: &Graph,
        blackboard: &GlobalBlackboard,
        initial: SearchState,
        target_short: &str,
        target_func_entry_bb: Option<NodeId>,
        deadline: Instant,
        from_name: &str,
        to_name: &str,
    ) -> CfgPathResult {
        let mut all_paths: Vec<CfgPath> = Vec::new();
        let mut stack = vec![initial];

        let mut explored = 0usize;
        let mut timed_out = false;

        while let Some(state) = stack.pop() {
            if Instant::now() >= deadline {
                timed_out = true;
                break;
            }

            if all_paths.len() >= self.max_paths {
                break;
            }

            explored += 1;

            if self.is_target_reached(graph, &state, target_short, target_func_entry_bb) {
                all_paths.push(CfgPath {
                    bb_sequence: state.bb_path.clone(),
                    instructions: state.instructions.clone(),
                    instruction_details: state.instruction_details.clone(),
                    branch_decisions: Vec::new(),
                    loop_iterations: Vec::new(),
                });
                if all_paths.len() >= self.max_paths {
                    break;
                }
            }

            if state.depth >= self.max_depth {
                continue;
            }

            for next_state in self.expand_state(graph, blackboard, &state) {
                stack.push(next_state);
            }
        }

        CfgPathResult {
            from_function: from_name.to_string(),
            to_function: to_name.to_string(),
            strategy: "all_paths".to_string(),
            paths: all_paths,
            timed_out,
            explored_nodes: explored,
        }
    }
}
