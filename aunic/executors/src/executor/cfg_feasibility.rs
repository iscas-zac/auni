//! CFG 路径可行性分析 Executor
//!
//! 接收一条跨语言 CFG 路径，分析其可行性，输出：
//! - 可行性状态（Feasible / Infeasible / Unknown）
//! - 分支决策序列（每个 if 走了真/假分支）
//! - 路径约束（变量需要满足的条件）
//! - 变量赋值（如果可行，给出一组满足约束的初始值）
//! - 环境条件（全局变量、文件系统等需要满足的条件，当前为扩展接口）
//!
//! # 数据格式设计
//!
//! ## BranchDecision — 分支决策
//!
//! 记录路径中每个条件分支的走向：
//!
//! ```ignore
//! BranchDecision {
//!     condition_text: "strcmp(command, \"square\") == 0",
//!     branch_taken: BranchSide::True,
//!     instruction_id: "dispatchCommand__BB0__i3_condition",
//!     bb_from: "dispatchCommand__BB0",
//!     bb_to: "dispatchCommand__BB1",
//!     source_file: Some("pathanalyzer.c"),
//!     source_line: Some(39),
//! }
//! ```
//!
//! ## PathConstraint — 路径约束
//!
//! 从分支决策推导出的变量约束：
//!
//! ```ignore
//! PathConstraint {
//!     variable: "command",
//!     op: ConstraintOp::Eq,
//!     value: "\"square\"",
//!     origin_decision: 0,       // 来自第 0 个分支决策
//!     source_file: Some("pathanalyzer.c"),
//!     source_line: Some(39),
//! }
//! ```
//!
//! ## VariableAssignment — 变量赋值
//!
//! 可行解中的一组变量初始值：
//!
//! ```ignore
//! VariableAssignment {
//!     variable: "command",
//!     value: "\"square\"",
//!     type_hint: Some("const char*"),
//!     source: "decision[0]",
//! }
//! ```
//!
//! ## EnvCondition — 环境条件
//!
//! 路径执行所需的环境条件（扩展接口）：
//!
//! ```ignore
//! EnvCondition {
//!     kind: EnvConditionKind::GlobalVariable,
//!     key: "argc",
//!     value: ">0",
//!     required: true,
//! }
//! ```
//!
//! ## FeasibilityResult — 完整结果
//!
//! ```ignore
//! FeasibilityResult {
//!     status: FeasibilityStatus::Feasible,
//!     branch_decisions: [BranchDecision { ... }],
//!     constraints: [PathConstraint { ... }],
//!     variable_assignments: [VariableAssignment { ... }],
//!     env_conditions: [EnvCondition { ... }],
//!     conflicts: [],
//! }
//! ```

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use aunic::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use aunic::graph::{Graph, NodeId, Relation};
use aunic::orchestrator::GlobalBlackboard;

use super::cfg_inter_path::CfgPath;
use super::cfg_path_executor::CfgPathExecutor;

// ──────────────────────────────────────────────────────────────
// 数据格式定义
// ──────────────────────────────────────────────────────────────

/// 分支走向
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BranchSide {
    True,
    False,
}

impl std::fmt::Display for BranchSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BranchSide::True => write!(f, "true"),
            BranchSide::False => write!(f, "false"),
        }
    }
}

/// 路径中一个条件分支的决策记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchDecision {
    pub condition_text: String,
    pub branch_taken: BranchSide,
    pub instruction_id: String,
    pub bb_from: String,
    pub bb_to: String,
    pub source_file: Option<String>,
    pub source_line: Option<u32>,
}

/// 约束比较运算符
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConstraintOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl std::fmt::Display for ConstraintOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConstraintOp::Eq => write!(f, "=="),
            ConstraintOp::Ne => write!(f, "!="),
            ConstraintOp::Lt => write!(f, "<"),
            ConstraintOp::Gt => write!(f, ">"),
            ConstraintOp::Le => write!(f, "<="),
            ConstraintOp::Ge => write!(f, ">="),
        }
    }
}

/// 从分支决策推导出的变量约束
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathConstraint {
    pub variable: String,
    pub op: ConstraintOp,
    pub value: String,
    pub origin_decision: usize,
    pub source_file: Option<String>,
    pub source_line: Option<u32>,
}

/// 可行解中的变量赋值
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariableAssignment {
    pub variable: String,
    pub value: String,
    pub type_hint: Option<String>,
    pub source: String,
}

/// 环境条件类型（可扩展）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnvConditionKind {
    GlobalVariable,
    FileSystem,
    TimeZone,
    Custom(String),
}

impl std::fmt::Display for EnvConditionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EnvConditionKind::GlobalVariable => write!(f, "global_var"),
            EnvConditionKind::FileSystem => write!(f, "filesystem"),
            EnvConditionKind::TimeZone => write!(f, "timezone"),
            EnvConditionKind::Custom(s) => write!(f, "custom:{}", s),
        }
    }
}

/// 路径执行所需的环境条件
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvCondition {
    pub kind: EnvConditionKind,
    pub key: String,
    pub value: String,
    pub required: bool,
}

/// 可行性状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeasibilityStatus {
    Feasible,
    Infeasible,
    Unknown,
}

impl std::fmt::Display for FeasibilityStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FeasibilityStatus::Feasible => write!(f, "FEASIBLE"),
            FeasibilityStatus::Infeasible => write!(f, "INFEASIBLE"),
            FeasibilityStatus::Unknown => write!(f, "UNKNOWN"),
        }
    }
}

/// 约束冲突信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictInfo {
    pub constraint_a: usize,
    pub constraint_b: usize,
    pub reason: String,
}

/// 路径可行性分析的完整结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeasibilityResult {
    pub status: FeasibilityStatus,
    pub branch_decisions: Vec<BranchDecision>,
    pub constraints: Vec<PathConstraint>,
    pub variable_assignments: Vec<VariableAssignment>,
    pub env_conditions: Vec<EnvCondition>,
    pub conflicts: Vec<ConflictInfo>,
}

impl FeasibilityResult {
    pub fn unknown() -> Self {
        Self {
            status: FeasibilityStatus::Unknown,
            branch_decisions: Vec::new(),
            constraints: Vec::new(),
            variable_assignments: Vec::new(),
            env_conditions: Vec::new(),
            conflicts: Vec::new(),
        }
    }

    pub fn format_summary(&self) -> String {
        let mut lines = Vec::new();

        lines.push(format!("Status: {}", self.status));

        if !self.branch_decisions.is_empty() {
            lines.push("Branch decisions:".to_string());
            for (i, d) in self.branch_decisions.iter().enumerate() {
                let file_str = d.source_file.as_ref().map(|f| {
                    let p = std::path::Path::new(f);
                    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone())
                }).unwrap_or_default();
                let line_str = d.source_line.map(|l| format!("L{}", l + 1)).unwrap_or_default();
                let loc = if file_str.is_empty() {
                    String::new()
                } else if line_str.is_empty() {
                    format!("{}: ", file_str)
                } else {
                    format!("{}:{}: ", file_str, line_str)
                };
                lines.push(format!("  [{}] {}if ({}) -> {}",
                    i, loc, d.condition_text, d.branch_taken));
            }
        }

        if !self.constraints.is_empty() {
            lines.push("Path constraints:".to_string());
            for (i, c) in self.constraints.iter().enumerate() {
                lines.push(format!("  [{}] {} {} {}  (from decision {})",
                    i, c.variable, c.op, c.value, c.origin_decision));
            }
        }

        if !self.variable_assignments.is_empty() {
            lines.push("Variable assignments (one feasible solution):".to_string());
            for a in &self.variable_assignments {
                let type_str = a.type_hint.as_ref().map(|t| format!(":{}", t)).unwrap_or_default();
                lines.push(format!("  {}{} = {}  (from {})", a.variable, type_str, a.value, a.source));
            }
        }

        if !self.env_conditions.is_empty() {
            lines.push("Environment conditions:".to_string());
            for e in &self.env_conditions {
                let req = if e.required { "required" } else { "optional" };
                lines.push(format!("  [{}] {} {} = {}", req, e.kind, e.key, e.value));
            }
        }

        if !self.conflicts.is_empty() {
            lines.push("Conflicts:".to_string());
            for c in &self.conflicts {
                lines.push(format!("  constraint[{}] vs constraint[{}]: {}",
                    c.constraint_a, c.constraint_b, c.reason));
            }
        }

        lines.join("\n")
    }
}

// ──────────────────────────────────────────────────────────────
// 分支决策提取
// ──────────────────────────────────────────────────────────────

/// 从 CFG 路径和图中提取分支决策序列
///
/// 遍历路径中相邻 BB 对，查找 control_flow 边上的 branch/condition 属性
pub fn extract_branch_decisions(graph: &Graph, path: &CfgPath) -> Vec<BranchDecision> {
    let mut decisions = Vec::new();

    for window in path.bb_sequence.windows(2) {
        let bb_from_name = &window[0];
        let bb_to_name = &window[1];

        let from_id = match find_node_by_name(graph, bb_from_name) {
            Some(id) => id,
            None => continue,
        };

        let condition_instr = find_condition_instruction(graph, from_id, path);

        for edge in graph.outgoing_edges(from_id) {
            if edge.relation != Relation::control_flow() {
                continue;
            }
            let to_node = match graph.get_node(edge.to) {
                Some(n) => n,
                None => continue,
            };
            if to_node.name != *bb_to_name {
                continue;
            }

            let branch_attr = edge.attributes.get("branch").cloned().unwrap_or_default();
            let condition_attr = edge.attributes.get("condition").cloned().unwrap_or_default();

            if branch_attr.is_empty() && condition_attr.is_empty() {
                continue;
            }

            let branch_taken = match branch_attr.as_str() {
                "true" => BranchSide::True,
                "false" => BranchSide::False,
                _ => {
                    if !condition_attr.is_empty() {
                        BranchSide::True
                    } else {
                        continue;
                    }
                }
            };

            let (instr_id, source_file, source_line) = match &condition_instr {
                Some((id, file, line)) => (id.clone(), file.clone(), *line),
                None => (String::new(), None, None),
            };

            decisions.push(BranchDecision {
                condition_text: condition_attr,
                branch_taken,
                instruction_id: instr_id,
                bb_from: bb_from_name.clone(),
                bb_to: bb_to_name.clone(),
                source_file,
                source_line,
            });
            break;
        }
    }

    decisions
}

fn find_node_by_name(graph: &Graph, name: &str) -> Option<NodeId> {
    graph.find_nodes_by_name(name).first().map(|n| n.id)
}

fn find_condition_instruction(
    graph: &Graph,
    bb_id: NodeId,
    path: &CfgPath,
) -> Option<(String, Option<String>, Option<u32>)> {
    let bb_attrs = graph.get_node(bb_id).and_then(|n| n.attributes.get("function").cloned())?;

    for detail in &path.instruction_details {
        if detail.kind == "condition" {
            if let Some(instr_func) = detail.attributes.get("function") {
                if instr_func == &bb_attrs {
                    return Some((detail.id.clone(), detail.file.clone(), detail.start_line));
                }
            }
        }
    }

    for edge in graph.outgoing_edges(bb_id) {
        if edge.relation != Relation::contains() {
            continue;
        }
        let child = graph.get_node(edge.to)?;
        if child.node_type.as_str() == "instruction" {
            let kind = child.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
            if kind == "condition" {
                let file = child.attributes.get("source_file").cloned();
                let line = child.attributes.get("start_line").and_then(|l| l.parse::<u32>().ok());
                return Some((child.name.clone(), file, line));
            }
        }
    }
    None
}

// ──────────────────────────────────────────────────────────────
// Dummy 约束求解
// ──────────────────────────────────────────────────────────────

/// 从分支决策推导路径约束（dummy 实现）
///
/// 当前仅处理简单的 `strcmp(x, "literal") == 0` 模式，
/// 将其转换为 `x == "literal"` 或 `x != "literal"` 约束。
/// 后续将替换为真正的约束求解器。
pub fn derive_constraints(decisions: &[BranchDecision]) -> Vec<PathConstraint> {
    let mut constraints = Vec::new();

    for (i, decision) in decisions.iter().enumerate() {
        let cond = &decision.condition_text;

        if let Some((var, val)) = parse_strcmp_eq(cond) {
            let op = match decision.branch_taken {
                BranchSide::True => ConstraintOp::Eq,
                BranchSide::False => ConstraintOp::Ne,
            };
            constraints.push(PathConstraint {
                variable: var,
                op,
                value: val,
                origin_decision: i,
                source_file: decision.source_file.clone(),
                source_line: decision.source_line,
            });
        } else if let Some((var, op, val)) = parse_simple_comparison(cond) {
            let effective_op = match decision.branch_taken {
                BranchSide::True => op,
                BranchSide::False => negate_op(op),
            };
            constraints.push(PathConstraint {
                variable: var,
                op: effective_op,
                value: val,
                origin_decision: i,
                source_file: decision.source_file.clone(),
                source_line: decision.source_line,
            });
        }
    }

    constraints
}

/// 解析 `strcmp(var, "literal") == 0` 模式
fn parse_strcmp_eq(cond: &str) -> Option<(String, String)> {
    let cond = cond.trim();

    if !cond.contains("strcmp") {
        return None;
    }

    let eq_pos = cond.rfind("== 0")?;
    let cmp_part = cond[..eq_pos].trim();

    let inner = cmp_part.strip_prefix("strcmp(")?.strip_suffix(")")?;
    let mut depth = 0;
    let mut split_pos = None;
    for (i, c) in inner.chars().enumerate() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                split_pos = Some(i);
                break;
            }
            _ => {}
        }
    }
    let comma = split_pos?;
    let var = inner[..comma].trim().to_string();
    let val_part = inner[comma + 1..].trim();

    if val_part.starts_with('"') && val_part.ends_with('"') && val_part.len() >= 2 {
        Some((var, val_part.to_string()))
    } else {
        None
    }
}

/// 解析简单的比较表达式 `var op literal`
fn parse_simple_comparison(cond: &str) -> Option<(String, ConstraintOp, String)> {
    let cond = cond.trim();

    let (op, op_len) = if let Some(pos) = cond.find("== ") {
        (ConstraintOp::Eq, 3)
    } else if let Some(pos) = cond.find("!= ") {
        (ConstraintOp::Ne, 3)
    } else if let Some(pos) = cond.find("<= ") {
        (ConstraintOp::Le, 3)
    } else if let Some(pos) = cond.find(">= ") {
        (ConstraintOp::Ge, 3)
    } else if let Some(pos) = cond.find("< ") {
        (ConstraintOp::Lt, 2)
    } else if let Some(pos) = cond.find("> ") {
        (ConstraintOp::Gt, 2)
    } else {
        return None;
    };

    let pos = cond.find(match op {
        ConstraintOp::Eq => "== ",
        ConstraintOp::Ne => "!= ",
        ConstraintOp::Le => "<= ",
        ConstraintOp::Ge => ">= ",
        ConstraintOp::Lt => "< ",
        ConstraintOp::Gt => "> ",
    })?;

    let var = cond[..pos].trim().to_string();
    let val = cond[pos + op_len..].trim().to_string();

    if var.is_empty() || val.is_empty() {
        return None;
    }

    Some((var, op, val))
}

fn negate_op(op: ConstraintOp) -> ConstraintOp {
    match op {
        ConstraintOp::Eq => ConstraintOp::Ne,
        ConstraintOp::Ne => ConstraintOp::Eq,
        ConstraintOp::Lt => ConstraintOp::Ge,
        ConstraintOp::Gt => ConstraintOp::Le,
        ConstraintOp::Le => ConstraintOp::Gt,
        ConstraintOp::Ge => ConstraintOp::Lt,
    }
}

/// 检查约束冲突（dummy 实现）
///
/// 当前仅检测同一变量的 Eq 约束冲突（如 x=="a" && x=="b"），
/// 以及 Eq 与 Ne 的冲突（如 x=="a" && x!="a"）。
pub fn find_conflicts(constraints: &[PathConstraint]) -> Vec<ConflictInfo> {
    let mut conflicts = Vec::new();

    for i in 0..constraints.len() {
        for j in (i + 1)..constraints.len() {
            let a = &constraints[i];
            let b = &constraints[j];

            if a.variable != b.variable {
                continue;
            }

            match (a.op, b.op) {
                (ConstraintOp::Eq, ConstraintOp::Eq) => {
                    if a.value != b.value {
                        conflicts.push(ConflictInfo {
                            constraint_a: i,
                            constraint_b: j,
                            reason: format!(
                                "{} {} {} but also {} {} {}",
                                a.variable, a.op, a.value,
                                b.variable, b.op, b.value
                            ),
                        });
                    }
                }
                (ConstraintOp::Eq, ConstraintOp::Ne) | (ConstraintOp::Ne, ConstraintOp::Eq) => {
                    if a.value == b.value {
                        conflicts.push(ConflictInfo {
                            constraint_a: i,
                            constraint_b: j,
                            reason: format!(
                                "{} == {} but also {} != {}",
                                a.variable, a.value,
                                b.variable, b.value
                            ),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    conflicts
}

/// 从约束推导变量赋值（dummy 实现）
///
/// 当前仅处理 Eq 约束，直接赋值。
/// 后续将替换为真正的约束求解器（如 Z3）。
pub fn derive_assignments(constraints: &[PathConstraint]) -> Vec<VariableAssignment> {
    let mut assignments = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for c in constraints {
        if c.op != ConstraintOp::Eq {
            continue;
        }
        if seen.contains(&c.variable) {
            continue;
        }
        seen.insert(c.variable.clone());
        assignments.push(VariableAssignment {
            variable: c.variable.clone(),
            value: c.value.clone(),
            type_hint: None,
            source: format!("decision[{}]", c.origin_decision),
        });
    }

    assignments
}

// ──────────────────────────────────────────────────────────────
// 公共分析接口
// ──────────────────────────────────────────────────────────────

/// 分析单条 CFG 路径的可行性
pub fn analyze_path_feasibility(graph: &Graph, path: &CfgPath) -> FeasibilityResult {
    let branch_decisions = extract_branch_decisions(graph, path);
    let constraints = derive_constraints(&branch_decisions);
    let conflicts = find_conflicts(&constraints);

    let status = if !conflicts.is_empty() {
        FeasibilityStatus::Infeasible
    } else if constraints.is_empty() {
        FeasibilityStatus::Unknown
    } else {
        FeasibilityStatus::Feasible
    };

    let variable_assignments = if status == FeasibilityStatus::Feasible {
        derive_assignments(&constraints)
    } else {
        Vec::new()
    };

    FeasibilityResult {
        status,
        branch_decisions,
        constraints,
        variable_assignments,
        env_conditions: Vec::new(),
        conflicts,
    }
}

/// 分析从 from 到 to 的所有路径的可行性
pub fn analyze_paths_feasibility(
    blackboard: &GlobalBlackboard,
    from: &str,
    to: &str,
    strategy: &str,
) -> Vec<FeasibilityResult> {
    let executor = CfgPathExecutor::new("feasibility_inner", "0.1.0")
        .with_timeout(10000)
        .with_max_paths(50);

    let path_result = executor.find_cfg_paths(blackboard, from, to, strategy);
    let graph = blackboard.graph();

    path_result.paths.iter().map(|path| {
        analyze_path_feasibility(graph, path)
    }).collect()
}

// ──────────────────────────────────────────────────────────────
// Executor trait 实现
// ──────────────────────────────────────────────────────────────

/// CFG 路径可行性分析 Executor
///
/// 接收 from/to/strategy 参数，先搜索路径，再分析每条路径的可行性。
pub struct CfgFeasibilityExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    timeout_ms: u64,
    max_paths: usize,
}

impl CfgFeasibilityExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "cfg_feasibility".to_string(),
            inputs: vec![
                DataDescriptor::new("cfg_nodes", DataType::GraphNodes {
                    node_types: vec!["basic_block".to_string(), "instruction".to_string()],
                }),
                DataDescriptor::new("cfg_edges", DataType::GraphEdges {
                    relations: vec!["control_flow".to_string(), "calls".to_string()],
                }),
            ],
            outputs: vec![
                DataDescriptor::new("feasibility", DataType::QueryResult),
            ],
            incremental: false,
            spawn_thread: false,
            environment: aunic::executor::EnvironmentConfig::default(),
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
            timeout_ms: 10000,
            max_paths: 50,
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
}

impl Executor for CfgFeasibilityExecutor {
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

    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String> {
        self.state = ExecutorState::Running;

        let from = context.task_config.params.get("from").cloned().unwrap_or_default();
        let to = context.task_config.params.get("to").cloned().unwrap_or_default();
        let strategy = context.task_config.params.get("strategy").cloned()
            .unwrap_or_else(|| "all_paths".to_string());

        if from.is_empty() || to.is_empty() {
            self.state = ExecutorState::Failed("Missing 'from' or 'to' parameter".to_string());
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                "CfgFeasibilityExecutor requires 'from' and 'to' parameters",
            ));
        }

        let command = format!("cfg-feasibility: {} --{}--> {}", from, strategy, to);

        let results = analyze_paths_feasibility(&context.blackboard, &from, &to, &strategy);

        let mut artifacts = HashMap::new();
        artifacts.insert("from".to_string(), from);
        artifacts.insert("to".to_string(), to);
        artifacts.insert("strategy".to_string(), strategy);
        artifacts.insert("path_count".to_string(), results.len().to_string());

        let feasible_count = results.iter().filter(|r| r.status == FeasibilityStatus::Feasible).count();
        let infeasible_count = results.iter().filter(|r| r.status == FeasibilityStatus::Infeasible).count();
        let unknown_count = results.iter().filter(|r| r.status == FeasibilityStatus::Unknown).count();

        artifacts.insert("feasible_count".to_string(), feasible_count.to_string());
        artifacts.insert("infeasible_count".to_string(), infeasible_count.to_string());
        artifacts.insert("unknown_count".to_string(), unknown_count.to_string());

        for (i, result) in results.iter().enumerate() {
            if i >= 10 { break; }
            artifacts.insert(format!("path_{}_status", i), result.status.to_string());
            artifacts.insert(format!("path_{}_decisions", i),
                result.branch_decisions.iter()
                    .map(|d| format!("{}->{}", d.condition_text, d.branch_taken))
                    .collect::<Vec<_>>()
                    .join("; "));
            if !result.variable_assignments.is_empty() {
                artifacts.insert(format!("path_{}_assignments", i),
                    result.variable_assignments.iter()
                        .map(|a| format!("{}={}", a.variable, a.value))
                        .collect::<Vec<_>>()
                        .join(", "));
            }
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

    fn set_environment(&mut self, env: aunic::executor::EnvironmentConfig) {
        self.descriptor.environment = env;
    }

    fn set_inputs(&mut self, inputs: Vec<DataDescriptor>) {
        self.descriptor.inputs = inputs;
    }

    fn set_outputs(&mut self, outputs: Vec<DataDescriptor>) {
        self.descriptor.outputs = outputs;
    }
}
