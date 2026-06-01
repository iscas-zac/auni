mod c_cfg;
mod java_cfg;

pub use c_cfg::CCfgBuilder;
pub use java_cfg::JavaCfgBuilder;

use aunic::graph::{Graph, NodeId, NodeType, Relation, Confidence, Provenance};
use aunic::location::{FileId, FilePosition, TextRange, TextPosition};
use aunic::orchestrator::{FragmentNode, FragmentEdge};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct BasicBlock {
    pub id: String,
    pub label: String,
    pub parent_function: String,
    pub instructions: Vec<Instruction>,
    pub terminator: Terminator,
}

#[derive(Debug, Clone)]
pub struct Instruction {
    pub id: String,
    pub kind: InstructionKind,
    pub text: String,
    pub location: Option<FilePosition>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InstructionKind {
    Assign,
    Call,
    Condition,
    Return,
    Load,
    Store,
    Phi,
    Other,
}

#[derive(Debug, Clone)]
pub enum Terminator {
    Jump(String),
    Branch {
        condition: String,
        true_bb: String,
        false_bb: String,
    },
    Switch {
        expr: String,
        cases: Vec<(String, String)>,
        default: Option<String>,
    },
    Return(Option<String>),
    CallReturn {
        target: String,
        return_bb: String,
    },
    Unreachable,
}

#[derive(Debug, Clone)]
pub struct FunctionCfg {
    pub function_name: String,
    pub function_signature: String,
    pub entry_bb: String,
    pub blocks: HashMap<String, BasicBlock>,
    pub location: Option<FilePosition>,
    pub source_file: Option<String>,
}

impl FunctionCfg {
    pub fn to_fragments(&self, trace_id: &str, tool: &str) -> (Vec<FragmentNode>, Vec<FragmentEdge>) {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();

        nodes.push(FragmentNode {
            id: format!("{}__cfg_entry", self.function_signature),
            node_type: "cfg_entry".to_string(),
            attributes: {
                let mut a = HashMap::new();
                a.insert("tool".to_string(), tool.to_string());
                a.insert("function".to_string(), self.function_signature.clone());
                a.insert("entry_bb".to_string(), self.entry_bb.clone());
                if let Some(ref sf) = self.source_file {
                    a.insert("source_file".to_string(), sf.clone());
                }
                a
            },
        });

        edges.push(FragmentEdge {
            from: self.function_signature.clone(),
            to: format!("{}__cfg_entry", self.function_signature),
            relation: "contains".to_string(),
            confidence: "accurate".to_string(),
            attributes: {
                let mut a = HashMap::new();
                a.insert("tool".to_string(), tool.to_string());
                a
            },
        });

        for (bb_id, bb) in &self.blocks {
            let mut bb_attrs = HashMap::new();
            bb_attrs.insert("tool".to_string(), tool.to_string());
            bb_attrs.insert("function".to_string(), self.function_signature.clone());
            bb_attrs.insert("label".to_string(), bb.label.clone());
            if let Some(ref sf) = self.source_file {
                bb_attrs.insert("source_file".to_string(), sf.clone());
            }

            nodes.push(FragmentNode {
                id: bb_id.clone(),
                node_type: "basic_block".to_string(),
                attributes: bb_attrs,
            });

            edges.push(FragmentEdge {
                from: format!("{}__cfg_entry", self.function_signature),
                to: bb_id.clone(),
                relation: "contains".to_string(),
                confidence: "accurate".to_string(),
                attributes: {
                    let mut a = HashMap::new();
                    a.insert("tool".to_string(), tool.to_string());
                    a
                },
            });

            for instr in &bb.instructions {
                let mut instr_attrs = HashMap::new();
                instr_attrs.insert("tool".to_string(), tool.to_string());
                instr_attrs.insert("kind".to_string(), format!("{:?}", instr.kind).to_lowercase());
                instr_attrs.insert("text".to_string(), instr.text.clone());
                if let Some(ref loc) = instr.location {
                    instr_attrs.insert("start_line".to_string(), loc.range.start.line.to_string());
                    instr_attrs.insert("start_column".to_string(), loc.range.start.column.to_string());
                    instr_attrs.insert("start_offset".to_string(), loc.range.start.offset.to_string());
                    instr_attrs.insert("end_line".to_string(), loc.range.end.line.to_string());
                    instr_attrs.insert("end_column".to_string(), loc.range.end.column.to_string());
                    instr_attrs.insert("end_offset".to_string(), loc.range.end.offset.to_string());
                }
                if let Some(ref sf) = self.source_file {
                    instr_attrs.insert("source_file".to_string(), sf.clone());
                }

                nodes.push(FragmentNode {
                    id: instr.id.clone(),
                    node_type: "instruction".to_string(),
                    attributes: instr_attrs,
                });

                edges.push(FragmentEdge {
                    from: bb_id.clone(),
                    to: instr.id.clone(),
                    relation: "contains".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("tool".to_string(), tool.to_string());
                        a
                    },
                });

                if instr.kind == InstructionKind::Call {
                    edges.push(FragmentEdge {
                        from: instr.id.clone(),
                        to: instr.text.clone(),
                        relation: "calls".to_string(),
                        confidence: "may".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a
                        },
                    });
                }
            }

            match &bb.terminator {
                Terminator::Jump(target) => {
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: target.clone(),
                        relation: "control_flow".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a.insert("branch".to_string(), "unconditional".to_string());
                            a
                        },
                    });
                }
                Terminator::Branch { condition, true_bb, false_bb } => {
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: true_bb.clone(),
                        relation: "control_flow".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a.insert("branch".to_string(), "true".to_string());
                            a.insert("condition".to_string(), condition.clone());
                            a
                        },
                    });
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: false_bb.clone(),
                        relation: "control_flow".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a.insert("branch".to_string(), "false".to_string());
                            a.insert("condition".to_string(), condition.clone());
                            a
                        },
                    });
                }
                Terminator::Switch { expr, cases, default } => {
                    for (value, target) in cases {
                        edges.push(FragmentEdge {
                            from: bb_id.clone(),
                            to: target.clone(),
                            relation: "control_flow".to_string(),
                            confidence: "accurate".to_string(),
                            attributes: {
                                let mut a = HashMap::new();
                                a.insert("tool".to_string(), tool.to_string());
                                a.insert("branch".to_string(), format!("case_{}", value));
                                a.insert("condition".to_string(), expr.clone());
                                a
                            },
                        });
                    }
                    if let Some(def_target) = default {
                        edges.push(FragmentEdge {
                            from: bb_id.clone(),
                            to: def_target.clone(),
                            relation: "control_flow".to_string(),
                            confidence: "accurate".to_string(),
                            attributes: {
                                let mut a = HashMap::new();
                                a.insert("tool".to_string(), tool.to_string());
                                a.insert("branch".to_string(), "default".to_string());
                                a.insert("condition".to_string(), expr.clone());
                                a
                            },
                        });
                    }
                }
                Terminator::Return(_) | Terminator::Unreachable => {}
                Terminator::CallReturn { target, return_bb } => {
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: target.clone(),
                        relation: "calls".to_string(),
                        confidence: "may".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a
                        },
                    });
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: return_bb.clone(),
                        relation: "control_flow".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a.insert("branch".to_string(), "return_from_call".to_string());
                            a
                        },
                    });
                }
            }
        }

        (nodes, edges)
    }
}

pub struct CfgBuilderContext {
    bb_counter: usize,
    instr_counter: usize,
}

impl CfgBuilderContext {
    pub fn new() -> Self {
        Self {
            bb_counter: 0,
            instr_counter: 0,
        }
    }

    pub fn next_bb_id(&mut self, func_sig: &str, hint: &str) -> String {
        let id = format!("{}__BB{}_{}", func_sig, self.bb_counter, hint);
        self.bb_counter += 1;
        id
    }

    pub fn next_instr_id(&mut self, func_sig: &str, kind: &str) -> String {
        let id = format!("{}__i{}_{}", func_sig, self.instr_counter, kind);
        self.instr_counter += 1;
        id
    }
}
