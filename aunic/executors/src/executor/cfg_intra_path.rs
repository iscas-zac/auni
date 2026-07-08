//! 函数内 CFG 路径组件
//!
//! 提供单个函数内部的基本块（BB）级操作：指令收集、控制流后继查询、
//! 返回块检测、调用点指令分割等。不涉及跨函数逻辑。
//!
//! # 典型用法
//!
//! ```ignore
//! let intra = CfgIntraPath::new();
//!
//! // 收集某个 BB 的所有指令名称
//! let instrs: Vec<String> = intra.collect_bb_instructions(graph, bb_id);
//! // 例: ["main__BB0__i0_assign", "main__BB0__i1_call", "main__BB0__i2_return"]
//!
//! // 收集带详细信息的指令
//! let details: Vec<InstructionInfo> = intra.collect_bb_instruction_details(graph, bb_id);
//! // 例: [
//! //   InstructionInfo { id: "main__BB0__i0_assign", kind: "assign",
//! //     text: "int x = 1", start_line: Some(10), start_column: Some(5), ... },
//! //   InstructionInfo { id: "main__BB0__i1_call", kind: "call",
//! //     text: "processWithFallback", start_line: Some(11), start_column: Some(9), ... },
//! // ]
//!
//! // 获取控制流后继 BB
//! let succs: Vec<NodeId> = intra.get_cf_successors(graph, bb_id);
//! // 例: [NodeId(5), NodeId(8)]  (分支的两个后继)
//!
//! // 在调用指令处分割，保证执行顺序正确
//! let (pre, pre_s, post, post_s) = intra.split_instructions_at_call(
//!     &details, &instrs, "main__BB0__i1_call"
//! );
//! // pre  = 调用指令及之前的指令 (含调用指令本身)
//! // post = 调用指令之后的指令 (函数返回后才会执行)
//! ```

use std::collections::HashSet;

use aunic::graph::{Graph, NodeId, NodeType, Relation};

/// 单条指令的详细信息
///
/// # 示例
///
/// 对于 Java 代码 `String result = dispatchCommand(cmd, arg);`（第 34 行第 9 列），
/// 生成的 InstructionInfo 大致为：
///
/// ```ignore
/// InstructionInfo {
///     id: "processWithFallback__BB0__i0_call",
///     kind: "call",
///     text: "dispatchCommand",
///     start_line: Some(33),      // 0-based, 即第 34 行
///     start_column: Some(8),     // 0-based, 即第 9 列
///     start_offset: Some(847),
///     end_line: Some(33),
///     end_column: Some(42),
///     end_offset: Some(881),
/// }
/// ```
#[derive(Debug, Clone)]
pub struct InstructionInfo {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub file: Option<String>,
    pub start_line: Option<u32>,
    pub start_column: Option<u32>,
    pub start_offset: Option<usize>,
    pub end_line: Option<u32>,
    pub end_column: Option<u32>,
    pub end_offset: Option<usize>,
    pub attributes: std::collections::HashMap<String, String>,
}

/// 函数内 CFG 路径操作集
///
/// 无状态的工具集合，所有方法以 `&self` + `&Graph` 为参数，
/// 可被 `CfgInterPath` 等上层组件自由调用。
pub struct CfgIntraPath;

impl CfgIntraPath {
    pub fn new() -> Self {
        Self
    }

    /// 收集一个 BB 内所有指令的名称
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `bb_id`: 基本块节点 ID
    ///
    /// # 输出
    /// 指令名称列表，按图中的 contains 边顺序排列
    ///
    /// # 示例
    ///
    /// 对于 `main` 函数的入口 BB，可能返回：
    /// ```ignore
    /// ["main__BB0__i0_assign", "main__BB0__i1_assign", "main__BB0__i2_call",
    ///  "main__BB0__i3_assign", "main__BB0__i4_call", "main__BB0__i5_call"]
    /// ```
    pub fn collect_bb_instructions(&self, graph: &Graph, bb_id: NodeId) -> Vec<String> {
        let mut instrs = Vec::new();
        for edge in graph.outgoing_edges(bb_id) {
            if edge.relation == Relation::contains() {
                if let Some(node) = graph.get_node(edge.to) {
                    if node.node_type.as_str() == "instruction" {
                        instrs.push(node.name.clone());
                    }
                }
            }
        }
        instrs
    }

    /// 收集一个 BB 内所有指令的详细信息（含源码位置和文本）
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `bb_id`: 基本块节点 ID
    ///
    /// # 输出
    /// `InstructionInfo` 列表，每条指令包含 kind（assign/call/condition/return 等）、
    /// text（源码文本）、源码行列号等
    ///
    /// # 示例
    ///
    /// 对于 C 函数 `Java_com_example_cfg_PathAnalyzer_dispatchCommand` 的入口 BB：
    /// ```ignore
    /// [
    ///   InstructionInfo { id: "..i0_assign", kind: "assign",
    ///     text: "const char *command = (*env)->GetStringUTFChars(env, cmd, 0)", ... },
    ///   InstructionInfo { id: "..i1_assign", kind: "assign",
    ///     text: "char result[256]", ... },
    ///   InstructionInfo { id: "..i2_call", kind: "call",
    ///     text: "strcmp(const char *,const char *):int", ... },
    ///   InstructionInfo { id: "..i3_condition", kind: "condition",
    ///     text: "strcmp(command, \"square\") == 0", ... },
    /// ]
    /// ```
    pub fn collect_bb_instruction_details(&self, graph: &Graph, bb_id: NodeId) -> Vec<InstructionInfo> {
        let bb_source_file = Self::resolve_source_file(graph, bb_id);
        let mut details = Vec::new();
        for edge in graph.outgoing_edges(bb_id) {
            if edge.relation == Relation::contains() {
                if let Some(node) = graph.get_node(edge.to) {
                    if node.node_type.as_str() == "instruction" {
                        let loc = node.source_location.as_ref();
                        let kind = node.attributes.get("kind").cloned().unwrap_or_default();
                        let text = node.attributes.get("text").cloned().unwrap_or_else(|| {
                            node.name.clone()
                        });
                        let file = node.attributes.get("source_file").cloned()
                            .or_else(|| bb_source_file.clone());
                        details.push(InstructionInfo {
                            id: node.name.clone(),
                            kind,
                            text,
                            file,
                            start_line: loc.map(|l| l.range.start.line),
                            start_column: loc.map(|l| l.range.start.column),
                            start_offset: loc.map(|l| l.range.start.offset),
                            end_line: loc.map(|l| l.range.end.line),
                            end_column: loc.map(|l| l.range.end.column),
                            end_offset: loc.map(|l| l.range.end.offset),
                            attributes: node.attributes.clone(),
                        });
                    }
                }
            }
        }
        details
    }

    fn resolve_source_file(graph: &Graph, bb_id: NodeId) -> Option<String> {
        if let Some(bb_node) = graph.get_node(bb_id) {
            if let Some(sf) = bb_node.attributes.get("source_file") {
                return Some(sf.clone());
            }
            if let Some(func_sig) = bb_node.attributes.get("function") {
                let func_type = NodeType::new("function");
                let method_type = NodeType::new("method");
                for node in graph.find_nodes_by_name(func_sig) {
                    if node.node_type == func_type || node.node_type == method_type {
                        if let Some(sf) = node.attributes.get("source_file") {
                            return Some(sf.clone());
                        }
                    }
                }
            }
        }
        None
    }

    /// 获取一个 BB 的控制流后继 BB 列表
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `bb_id`: 基本块节点 ID
    ///
    /// # 输出
    /// 通过 `control_flow` 边连接的后继 BB 的 NodeId 列表
    ///
    /// # 示例
    ///
    /// 对于包含 `if (x > 0)` 条件分支的 BB：
    /// ```ignore
    /// [NodeId(12), NodeId(15)]  // true 分支和 false 分支
    /// ```
    ///
    /// 对于顺序执行的 BB：
    /// ```ignore
    /// [NodeId(7)]  // 唯一后继
    /// ```
    pub fn get_cf_successors(&self, graph: &Graph, bb_id: NodeId) -> Vec<NodeId> {
        graph.outgoing_edges(bb_id)
            .into_iter()
            .filter(|e| e.relation == Relation::control_flow())
            .map(|e| e.to)
            .collect()
    }

    /// 判断一个 BB 是否是返回块
    ///
    /// 两种判定条件（满足其一即可）：
    /// 1. BB 内包含 kind="return" 的指令
    /// 2. BB 没有任何控制流后继
    ///
    /// # 示例
    ///
    /// ```ignore
    /// // 包含 `return result;` 的 BB → true
    /// // 包含 `if (...) { return; }` 但还有后继的 BB → false
    /// // 函数末尾无 return 但无后继的 BB → true
    /// ```
    pub fn is_return_bb(&self, graph: &Graph, bb_id: NodeId) -> bool {
        for edge in graph.outgoing_edges(bb_id) {
            if edge.relation == Relation::contains() {
                if let Some(node) = graph.get_node(edge.to) {
                    if node.node_type.as_str() == "instruction" {
                        let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                        if kind == "return" {
                            return true;
                        }
                    }
                }
            }
        }
        self.get_cf_successors(graph, bb_id).is_empty()
    }

    /// 找到一个 BB 内所有调用指令的名称
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `bb_id`: 基本块节点 ID
    ///
    /// # 输出
    /// 所有 kind="call" 的指令名称集合
    ///
    /// # 示例
    ///
    /// 对于 `main` 函数的入口 BB（含多个调用）：
    /// ```ignore
    /// {
    ///   "main__BB0__i2_call",
    ///   "main__BB0__i4_call",
    ///   "main__BB0__i5_call",
    ///   "main__BB0__i8_call",
    /// }
    /// ```
    pub fn find_call_instr_names_in_bb(&self, graph: &Graph, bb_id: NodeId) -> HashSet<String> {
        let mut names = HashSet::new();
        for bb_edge in graph.outgoing_edges(bb_id) {
            if bb_edge.relation != Relation::contains() {
                continue;
            }
            if let Some(instr_node) = graph.get_node(bb_edge.to) {
                if instr_node.node_type.as_str() == "instruction" {
                    let kind = instr_node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                    if kind == "call" {
                        names.insert(instr_node.name.clone());
                    }
                }
            }
        }
        names
    }

    /// 在指定调用指令处分割指令列表，保证跨函数执行顺序正确
    ///
    /// 当搜索到函数调用时，调用指令之前的指令（含调用指令本身）应立即输出，
    /// 调用指令之后的指令应在被调函数返回后再输出。
    ///
    /// # 输入
    /// - `details`: 当前已收集的指令详情列表
    /// - `instrs`: 当前已收集的指令名称列表
    /// - `call_instr_name`: 要在其处分割的调用指令名称
    ///
    /// # 输出
    /// `(pre_details, pre_instrs, post_details, post_instrs)` 四元组：
    /// - `pre_*`: 调用指令及之前的（含调用指令本身）
    /// - `post_*`: 调用指令之后的（存入 CallStackEntry，返回后恢复）
    ///
    /// # 示例
    ///
    /// 假设 main 的 BB 中有如下指令序列：
    /// ```text
    /// i0_assign: PathAnalyzer analyzer = new PathAnalyzer()
    /// i1_assign: int[] testData = { 5, -3, 10, 0, 42 }
    /// i2_call:   analyzePath                          ← 不是本次调用的目标
    /// i3_assign: int classified = ...
    /// ...
    /// i8_call:   processWithFallback                  ← 本次在此处进入被调函数
    /// i9_assign: int fallback = ...                   ← 返回后才执行
    /// ```
    ///
    /// 调用 `split_instructions_at_call(details, instrs, "main__BB0__i8_call")` 返回：
    /// ```ignore
    /// pre  = [i0_assign, i1_assign, i2_call, i3_assign, ..., i8_call]
    /// post = [i9_assign, ...]
    /// ```
    pub fn split_instructions_at_call(
        &self,
        details: &[InstructionInfo],
        instrs: &[String],
        call_instr_name: &str,
    ) -> (Vec<InstructionInfo>, Vec<String>, Vec<InstructionInfo>, Vec<String>) {
        let mut call_idx: Option<usize> = None;
        for (i, detail) in details.iter().enumerate() {
            if detail.id == call_instr_name {
                call_idx = Some(i);
                break;
            }
        }

        match call_idx {
            Some(idx) => {
                let pre_details = details[..=idx].to_vec();
                let pre_instrs = instrs[..=idx].to_vec();
                let post_details = if idx + 1 < details.len() {
                    details[idx + 1..].to_vec()
                } else {
                    Vec::new()
                };
                let post_instrs = if idx + 1 < instrs.len() {
                    instrs[idx + 1..].to_vec()
                } else {
                    Vec::new()
                };
                (pre_details, pre_instrs, post_details, post_instrs)
            }
            None => {
                (details.to_vec(), instrs.to_vec(), Vec::new(), Vec::new())
            }
        }
    }

    /// 从 BB 名称中提取所属函数的前缀
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `bb_id`: 基本块节点 ID
    ///
    /// # 输出
    /// BB 名称中 `__BB` 之前的部分，即函数名
    ///
    /// # 示例
    ///
    /// ```ignore
    /// // BB 名 "processWithFallback__BB0" → "processWithFallback"
    /// // BB 名 "Java_com_example_cfg_PathAnalyzer_dispatchCommand__BB1" → "Java_com_example_cfg_PathAnalyzer_dispatchCommand"
    /// // BB 名 "some_block" (无 __BB) → "some_block"
    /// ```
    pub fn extract_func_prefix_from_bb_name(&self, graph: &Graph, bb_id: NodeId) -> Option<String> {
        graph.get_node(bb_id).and_then(|n| {
            n.attributes.get("function").cloned()
                .or_else(|| Some(n.name.clone()))
        })
    }
}
