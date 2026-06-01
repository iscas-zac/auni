//! 跨语言（JNI）CFG 解析组件
//!
//! 处理 Java native 方法到 C JNI 实现函数之间的调用关系解析。
//! 当 Java 方法声明为 `native` 时，其实现位于 C 侧的 `Java_` 前缀函数中，
//! 本组件负责沿着 `calls` 边找到这些 JNI 函数，并解析其入口基本块。
//!
//! # 典型用法
//!
//! ```ignore
//! let jni = CfgJniResolver::new();
//!
//! // 找到 Java native 方法 processWithFallback 对应的 C JNI 入口 BB
//! let entry_bb: Option<NodeId> = jni.find_func_first_bb(blackboard, "processWithFallback");
//! // 例: Some(NodeId(25))  → processWithFallback__BB0
//!
//! // 找到一个 BB 内所有调用目标（含 JNI 透传）
//! let targets: Vec<(NodeId, NodeId)> = jni.find_call_targets_from_bb(graph, bb_id);
//! // 例: [
//! //   (NodeId(10), NodeId(18)),  // i0_call --calls--> dispatchCommand (Java method)
//! //   (NodeId(10), NodeId(22)),  // i0_call --calls--> Java_com_example_..._dispatchCommand (C JNI)
//! // ]
//! ```

use std::collections::HashSet;

use aunic::graph::{Graph, NodeId, Relation};
use aunic::orchestrator::GlobalBlackboard;

/// 跨语言（JNI）CFG 解析器
///
/// 无状态的工具集合，提供 JNI 边界穿越和函数入口 BB 解析能力。
pub struct CfgJniResolver;

impl CfgJniResolver {
    pub fn new() -> Self {
        Self
    }

    /// 跟随 JNI 调用：从一个节点出发，找到所有通过 `calls` 边连接的
    /// 名称以 `Java_` 开头的 C JNI 实现函数
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `node_id`: 起始节点 ID（通常是 Java native 方法节点）
    ///
    /// # 输出
    /// JNI C 函数节点的 NodeId 列表
    ///
    /// # 示例
    ///
    /// ```ignore
    /// // 从 Java 方法 "dispatchCommand" 出发
    /// follow_jni_calls(graph, dispatch_command_id)
    /// // → [NodeId(22)]  // Java_com_example_cfg_PathAnalyzer_dispatchCommand
    /// ```
    pub fn follow_jni_calls(&self, graph: &Graph, node_id: NodeId) -> Vec<NodeId> {
        let mut jni_targets = Vec::new();
        for edge in graph.outgoing_edges(node_id) {
            if edge.relation == Relation::Calls {
                if let Some(target) = graph.get_node(edge.to) {
                    if target.node_type.as_str() == "function" && target.name.starts_with("Java_") {
                        jni_targets.push(edge.to);
                    }
                }
            }
        }
        jni_targets
    }

    /// 尝试解析一个函数节点的入口基本块
    ///
    /// 按以下优先级查找：
    /// 1. 函数 → cfg_entry → 包含 `_entry` 或 `__BB0_` 的 BB
    /// 2. 函数 → cfg_entry → 第一个 BB（兜底）
    /// 3. 函数 → 直接包含的名称以 `__BB0_` 开头的 BB
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `func_id`: 函数节点 ID
    ///
    /// # 输出
    /// 入口 BB 的 NodeId，若无法解析则返回 None
    ///
    /// # 示例
    ///
    /// ```ignore
    /// // Java 函数 processWithFallback
    /// try_resolve_entry_bb(graph, process_with_fallback_id)
    /// // → Some(NodeId(15))  // processWithFallback__cfg_entry → processWithFallback__BB0
    ///
    /// // C JNI 函数 Java_com_example_cfg_PathAnalyzer_dispatchCommand
    /// try_resolve_entry_bb(graph, jni_dispatch_id)
    /// // → Some(NodeId(25))  // Java_..._dispatchCommand__BB0
    /// ```
    pub fn try_resolve_entry_bb(&self, graph: &Graph, func_id: NodeId) -> Option<NodeId> {
        let func_name = graph.get_node(func_id)?.name.clone();

        let cfg_entry_name = format!("{}__cfg_entry", func_name);
        for edge in graph.outgoing_edges(func_id) {
            if edge.relation == Relation::Contains {
                if let Some(child) = graph.get_node(edge.to) {
                    if child.node_type.as_str() == "cfg_entry" || child.name == cfg_entry_name {
                        for inner_edge in graph.outgoing_edges(edge.to) {
                            if inner_edge.relation == Relation::Contains {
                                if let Some(bb) = graph.get_node(inner_edge.to) {
                                    if bb.node_type.as_str() == "basic_block" {
                                        if bb.name.contains("_entry") || bb.name.contains("__BB0_") {
                                            return Some(inner_edge.to);
                                        }
                                    }
                                }
                            }
                        }
                        for inner_edge in graph.outgoing_edges(edge.to) {
                            if inner_edge.relation == Relation::Contains {
                                if let Some(bb) = graph.get_node(inner_edge.to) {
                                    if bb.node_type.as_str() == "basic_block" {
                                        return Some(inner_edge.to);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let prefix = format!("{}__BB0_", func_name);
        for edge in graph.outgoing_edges(func_id) {
            if edge.relation == Relation::Contains {
                if let Some(child) = graph.get_node(edge.to) {
                    if child.node_type.as_str() == "basic_block" && child.name.starts_with(&prefix) {
                        return Some(edge.to);
                    }
                }
            }
        }

        None
    }

    /// 通过函数名前缀查找函数的入口基本块
    ///
    /// 先在黑板上按前缀查找函数节点，再解析其入口 BB。
    /// 如果函数是 Java native 方法，还会跟随 JNI calls 边到 C 实现函数。
    ///
    /// # 输入
    /// - `blackboard`: 全局黑板
    /// - `func_prefix`: 函数名前缀（如 "main"、"processWithFallback"、"strcmp"）
    ///
    /// # 输出
    /// 入口 BB 的 NodeId
    ///
    /// # 示例
    ///
    /// ```ignore
    /// // Java 方法（有 CFG）
    /// find_func_first_bb(blackboard, "main")
    /// // → Some(NodeId(3))  // main__BB0
    ///
    /// // Java native 方法（需穿越到 C 侧）
    /// find_func_first_bb(blackboard, "dispatchCommand")
    /// // → Some(NodeId(25))  // Java_com_example_..._dispatchCommand__BB0
    ///
    /// // C 库函数（无 CFG）
    /// find_func_first_bb(blackboard, "strcmp")
    /// // → None  (strcmp 没有构建 CFG)
    /// ```
    pub fn find_func_first_bb(&self, blackboard: &GlobalBlackboard, func_prefix: &str) -> Option<NodeId> {
        let graph = blackboard.graph();

        let func_id = blackboard.find_node_id_by_prefix(func_prefix)?;

        if let Some(bb) = self.try_resolve_entry_bb(graph, func_id) {
            return Some(bb);
        }

        let jni_targets = self.follow_jni_calls(graph, func_id);
        for jni_func_id in jni_targets {
            if let Some(bb) = self.try_resolve_entry_bb(graph, jni_func_id) {
                return Some(bb);
            }
        }

        None
    }

    /// 从任意节点出发解析入口基本块
    ///
    /// 与 `find_func_first_bb` 不同，此方法接受 NodeId 而非函数名前缀，
    /// 用于搜索过程中动态解析调用目标的入口 BB。
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `node_id`: 任意节点 ID（可以是函数、方法、或已经是 BB）
    ///
    /// # 输出
    /// 入口 BB 的 NodeId
    ///
    /// # 示例
    ///
    /// ```ignore
    /// // 传入 Java 方法节点
    /// resolve_entry_bb_from_node(graph, dispatch_command_method_id)
    /// // → Some(NodeId(25))  // 自动穿越到 C JNI 入口 BB
    ///
    /// // 传入已经是 BB 的节点
    /// resolve_entry_bb_from_node(graph, some_bb_id)
    /// // → Some(some_bb_id)  // 直接返回
    /// ```
    pub fn resolve_entry_bb_from_node(&self, graph: &Graph, node_id: NodeId) -> Option<NodeId> {
        if let Some(node) = graph.get_node(node_id) {
            if node.node_type.as_str() == "basic_block" {
                return Some(node_id);
            }
        }

        if let Some(bb) = self.try_resolve_entry_bb(graph, node_id) {
            return Some(bb);
        }

        let jni_targets = self.follow_jni_calls(graph, node_id);
        for jni_func_id in jni_targets {
            if let Some(bb) = self.try_resolve_entry_bb(graph, jni_func_id) {
                return Some(bb);
            }
        }

        None
    }

    /// 找到一个 BB 内所有调用指令的调用目标（含 JNI 透传）
    ///
    /// 遍历 BB 内的 call 指令，对每个 call 指令沿 `calls` 边找到目标函数，
    /// 并自动跟随 JNI 边界到 C 实现函数。
    ///
    /// # 输入
    /// - `graph`: 全局图
    /// - `bb_id`: 基本块节点 ID
    ///
    /// # 输出
    /// `(调用指令ID, 目标函数ID)` 元组列表，已去重
    ///
    /// # 示例
    ///
    /// 对于 `processWithFallback` 的入口 BB，其中调用了 `dispatchCommand`：
    /// ```ignore
    /// find_call_targets_from_bb(graph, process_with_fallback_bb_id)
    /// // → [
    /// //   (NodeId(10), NodeId(18)),  // i0_call → dispatchCommand (Java method)
    /// //   (NodeId(10), NodeId(22)),  // i0_call → Java_..._dispatchCommand (C JNI, 自动跟随)
    /// // ]
    /// ```
    ///
    /// 对于 `dispatchCommand`（C JNI）的入口 BB，其中调用了 `strcmp`：
    /// ```ignore
    /// find_call_targets_from_bb(graph, dispatch_command_bb_id)
    /// // → [
    /// //   (NodeId(30), NodeId(35)),  // i2_call → strcmp
    /// // ]
    /// ```
    pub fn find_call_targets_from_bb(&self, graph: &Graph, bb_id: NodeId) -> Vec<(NodeId, NodeId)> {
        let mut targets = Vec::new();
        let mut seen = HashSet::new();
        for bb_edge in graph.outgoing_edges(bb_id) {
            if bb_edge.relation != Relation::Contains {
                continue;
            }
            if let Some(instr_node) = graph.get_node(bb_edge.to) {
                if instr_node.node_type.as_str() != "instruction" {
                    continue;
                }
                let kind = instr_node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                if kind != "call" {
                    continue;
                }
                for call_edge in graph.outgoing_edges(bb_edge.to) {
                    if call_edge.relation == Relation::Calls {
                        if seen.insert(call_edge.to) {
                            targets.push((bb_edge.to, call_edge.to));
                        }
                        let jni_targets = self.follow_jni_calls(graph, call_edge.to);
                        for jni_id in jni_targets {
                            if seen.insert(jni_id) {
                                targets.push((bb_edge.to, jni_id));
                            }
                        }
                    }
                }
            }
        }
        targets
    }
}
