mod c_cfg;
mod java_cfg;

pub use c_cfg::CCfgBuilder;
pub use java_cfg::JavaCfgBuilder;

use aunic::graph::{Graph, NodeId, NodeType, Relation, Confidence, Provenance};
use aunic::location::{FileId, FilePosition, TextRange, TextPosition};
use aunic::orchestrator::{FragmentNode, FragmentEdge, NodeSpec, EdgeSpec};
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
    /// Structured properties extracted by the frontend (e.g. return_value, lhs_var, callee)
    pub properties: HashMap<String, String>,
}

impl Instruction {
    pub fn new(id: String, kind: InstructionKind, text: String, location: Option<FilePosition>) -> Self {
        Self { id, kind, text, location, properties: HashMap::new() }
    }

    pub fn with_property(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    /// Extract lhs variable name from text like "Type var = ..." or "var = ..."
    pub fn extract_lhs_var(text: &str) -> Option<String> {
        let eq_pos = text.find('=')?;
        let lhs = text[..eq_pos].trim();
        if lhs.is_empty() {
            return None;
        }
        Some(lhs.split_whitespace().last().unwrap_or(lhs).to_string())
    }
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
    Throw {
        exception_type: String,
    },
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

        // No cfg_entry pseudo-node: function directly contains basic blocks.
        // Entry/exit blocks are marked with entry_of/exit_of edges.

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

            // Function contains basic block
            edges.push(FragmentEdge {
                from: self.function_signature.clone(),
                to: bb_id.clone(),
                relation: "contains".to_string(),
                confidence: "accurate".to_string(),
                attributes: {
                    let mut a = HashMap::new();
                    a.insert("tool".to_string(), tool.to_string());
                    a
                },
            });

            // Mark entry block with entry_of edge (bb → function)
            if *bb_id == self.entry_bb {
                edges.push(FragmentEdge {
                    from: bb_id.clone(),
                    to: self.function_signature.clone(),
                    relation: "entry_of".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("tool".to_string(), tool.to_string());
                        a
                    },
                });
            }

            // Mark exit blocks with exit_of edge (bb → function)
            let is_exit = match &bb.terminator {
                Terminator::Return(_) => true,
                Terminator::Unreachable => true,
                Terminator::Throw { .. } => true,
                _ => false,
            };
            if is_exit {
                edges.push(FragmentEdge {
                    from: bb_id.clone(),
                    to: self.function_signature.clone(),
                    relation: "exit_of".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("tool".to_string(), tool.to_string());
                        a
                    },
                });
            }

            // Basic block contains instructions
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

            // Control flow edges between basic blocks
            // Use specialized relation types instead of generic "control_flow" + branch attribute
            match &bb.terminator {
                Terminator::Jump(target) => {
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: target.clone(),
                        relation: "cf_unconditional".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a
                        },
                    });
                }
                Terminator::Branch { condition, true_bb, false_bb } => {
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: true_bb.clone(),
                        relation: "cf_true".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a.insert("condition".to_string(), condition.clone());
                            a
                        },
                    });
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: false_bb.clone(),
                        relation: "cf_false".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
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
                            relation: "cf_switch".to_string(),
                            confidence: "accurate".to_string(),
                            attributes: {
                                let mut a = HashMap::new();
                                a.insert("tool".to_string(), tool.to_string());
                                a.insert("case_value".to_string(), value.clone());
                                a.insert("condition".to_string(), expr.clone());
                                a
                            },
                        });
                    }
                    if let Some(def_target) = default {
                        edges.push(FragmentEdge {
                            from: bb_id.clone(),
                            to: def_target.clone(),
                            relation: "cf_default".to_string(),
                            confidence: "accurate".to_string(),
                            attributes: {
                                let mut a = HashMap::new();
                                a.insert("tool".to_string(), tool.to_string());
                                a.insert("condition".to_string(), expr.clone());
                                a
                            },
                        });
                    }
                }
                Terminator::Return(_) | Terminator::Unreachable => {}
                Terminator::Throw { exception_type } => {
                    edges.push(FragmentEdge {
                        from: bb_id.clone(),
                        to: self.function_signature.clone(),
                        relation: "throws".to_string(),
                        confidence: "may".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a.insert("exception_type".to_string(), exception_type.clone());
                            a
                        },
                    });
                }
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
                        relation: "cf_return_from_call".to_string(),
                        confidence: "accurate".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a
                        },
                    });
                }
            }
        }

        (nodes, edges)
    }

    /// Convert to NodeSpec/EdgeSpec for direct merge_batch.
    /// Internal tools should prefer this over to_fragments to avoid
    /// String→typed parsing overhead.
    pub fn to_specs(&self, trace_id: &str, tool: &str) -> (Vec<NodeSpec>, Vec<EdgeSpec>) {
        let mut node_specs = Vec::new();
        let mut edge_specs = Vec::new();

        let provenance = Provenance::new(tool, "", trace_id);

        for (bb_id, bb) in &self.blocks {
            let mut bb_attrs = HashMap::new();
            bb_attrs.insert("tool".to_string(), tool.to_string());
            bb_attrs.insert("function".to_string(), self.function_signature.clone());
            bb_attrs.insert("label".to_string(), bb.label.clone());
            if let Some(ref sf) = self.source_file {
                bb_attrs.insert("source_file".to_string(), sf.clone());
            }

            node_specs.push(NodeSpec {
                name: bb_id.clone(),
                node_type: NodeType::new("basic_block"),
                attributes: bb_attrs,
                source_location: None,
            });

            // Function contains basic block
            edge_specs.push(EdgeSpec {
                from_name: self.function_signature.clone(),
                to_name: bb_id.clone(),
                relation: Relation::contains(),
                confidence: Confidence::Accurate,
                provenance: provenance.clone(),
                attributes: HashMap::new(),
            });

            // Mark entry block
            if *bb_id == self.entry_bb {
                edge_specs.push(EdgeSpec {
                    from_name: bb_id.clone(),
                    to_name: self.function_signature.clone(),
                    relation: Relation::new(Relation::ENTRY_OF),
                    confidence: Confidence::Accurate,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });
            }

            // Mark exit blocks
            let is_exit = match &bb.terminator {
                Terminator::Return(_) => true,
                Terminator::Unreachable => true,
                Terminator::Throw { .. } => true,
                _ => false,
            };
            if is_exit {
                edge_specs.push(EdgeSpec {
                    from_name: bb_id.clone(),
                    to_name: self.function_signature.clone(),
                    relation: Relation::new(Relation::EXIT_OF),
                    confidence: Confidence::Accurate,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });
            }

            // Basic block contains instructions
            for instr in &bb.instructions {
                let mut instr_attrs = HashMap::new();
                instr_attrs.insert("tool".to_string(), tool.to_string());
                instr_attrs.insert("kind".to_string(), format!("{:?}", instr.kind).to_lowercase());
                instr_attrs.insert("text".to_string(), instr.text.clone());
                for (k, v) in &instr.properties {
                    instr_attrs.insert(k.clone(), v.clone());
                }
                if let Some(ref sf) = self.source_file {
                    instr_attrs.insert("source_file".to_string(), sf.clone());
                }

                let source_location = instr.location.clone();

                node_specs.push(NodeSpec {
                    name: instr.id.clone(),
                    node_type: NodeType::new("instruction"),
                    attributes: instr_attrs,
                    source_location,
                });

                edge_specs.push(EdgeSpec {
                    from_name: bb_id.clone(),
                    to_name: instr.id.clone(),
                    relation: Relation::contains(),
                    confidence: Confidence::Accurate,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });

                if instr.kind == InstructionKind::Call {
                    edge_specs.push(EdgeSpec {
                        from_name: instr.id.clone(),
                        to_name: instr.text.clone(),
                        relation: Relation::calls(),
                        confidence: Confidence::May,
                        provenance: provenance.clone(),
                        attributes: HashMap::new(),
                    });
                }
            }

            // Control flow edges
            match &bb.terminator {
                Terminator::Jump(target) => {
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.clone(),
                        to_name: target.clone(),
                        relation: Relation::cf_unconditional(),
                        confidence: Confidence::Accurate,
                        provenance: provenance.clone(),
                        attributes: HashMap::new(),
                    });
                }
                Terminator::Branch { condition, true_bb, false_bb } => {
                    let mut true_attrs = HashMap::new();
                    true_attrs.insert("condition".to_string(), condition.clone());
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.clone(),
                        to_name: true_bb.clone(),
                        relation: Relation::cf_true(),
                        confidence: Confidence::Accurate,
                        provenance: provenance.clone(),
                        attributes: true_attrs,
                    });
                    let mut false_attrs = HashMap::new();
                    false_attrs.insert("condition".to_string(), condition.clone());
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.clone(),
                        to_name: false_bb.clone(),
                        relation: Relation::cf_false(),
                        confidence: Confidence::Accurate,
                        provenance: provenance.clone(),
                        attributes: false_attrs,
                    });
                }
                Terminator::Switch { expr, cases, default } => {
                    for (value, target) in cases {
                        let mut attrs = HashMap::new();
                        attrs.insert("case_value".to_string(), value.clone());
                        attrs.insert("condition".to_string(), expr.clone());
                        edge_specs.push(EdgeSpec {
                            from_name: bb_id.clone(),
                            to_name: target.clone(),
                            relation: Relation::cf_switch(),
                            confidence: Confidence::Accurate,
                            provenance: provenance.clone(),
                            attributes: attrs,
                        });
                    }
                    if let Some(def_target) = default {
                        let mut attrs = HashMap::new();
                        attrs.insert("condition".to_string(), expr.clone());
                        edge_specs.push(EdgeSpec {
                            from_name: bb_id.clone(),
                            to_name: def_target.clone(),
                            relation: Relation::cf_default(),
                            confidence: Confidence::Accurate,
                            provenance: provenance.clone(),
                            attributes: attrs,
                        });
                    }
                }
                Terminator::Return(_) | Terminator::Unreachable => {}
                Terminator::Throw { exception_type } => {
                    let mut attrs = HashMap::new();
                    attrs.insert("exception_type".to_string(), exception_type.clone());
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.clone(),
                        to_name: self.function_signature.clone(),
                        relation: Relation::throws(),
                        confidence: Confidence::May,
                        provenance: provenance.clone(),
                        attributes: attrs,
                    });
                }
                Terminator::CallReturn { target, return_bb } => {
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.clone(),
                        to_name: target.clone(),
                        relation: Relation::calls(),
                        confidence: Confidence::May,
                        provenance: provenance.clone(),
                        attributes: HashMap::new(),
                    });
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.clone(),
                        to_name: return_bb.clone(),
                        relation: Relation::cf_return_from_call(),
                        confidence: Confidence::Accurate,
                        provenance: provenance.clone(),
                        attributes: HashMap::new(),
                    });
                }
            }
        }

        (node_specs, edge_specs)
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
