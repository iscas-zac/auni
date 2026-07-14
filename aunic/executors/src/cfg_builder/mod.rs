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
    pub id: u64,
    pub label: String,
    pub parent_function: String,
    pub instructions: Vec<Instruction>,
    pub terminator: Terminator,
    pub attributes: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Instruction {
    pub id: u64,
    pub kind: InstructionKind,
    pub text: String,
    pub location: Option<FilePosition>,
    pub properties: HashMap<String, String>,
    pub attributes: HashMap<String, String>,
}

impl Instruction {
    pub fn new(id: u64, kind: InstructionKind, text: String, location: Option<FilePosition>) -> Self {
        Self { id, kind, text, location, properties: HashMap::new(), attributes: HashMap::new() }
    }

    pub fn with_property(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    pub fn with_attribute(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.attributes.insert(key.into(), value.into());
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
    Jump(u64),
    Branch {
        condition: String,
        true_bb: u64,
        false_bb: u64,
    },
    Switch {
        expr: String,
        cases: Vec<(String, u64)>,
        default: Option<u64>,
    },
    Return(Option<String>),
    Throw {
        exception_type: String,
    },
    CallReturn {
        target: String,
        return_bb: u64,
    },
    Unreachable,
}

#[derive(Debug, Clone)]
pub struct FunctionCfg {
    pub function_name: String,
    pub function_signature: String,
    pub entry_bb: u64,
    pub blocks: HashMap<u64, BasicBlock>,
    pub location: Option<FilePosition>,
    pub source_file: Option<String>,
}

impl FunctionCfg {
    pub fn to_fragments(&self, trace_id: &str, tool: &str) -> (Vec<FragmentNode>, Vec<FragmentEdge>) {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();

        let mut next_id: i64 = 0;
        let mut bb_local_to_global: HashMap<u64, i64> = HashMap::new();

        let function_id = next_id;
        next_id += 1;

        let mut func_attrs = HashMap::new();
        func_attrs.insert("tool".to_string(), tool.to_string());
        func_attrs.insert("name".to_string(), self.function_name.clone());
        func_attrs.insert("signature".to_string(), self.function_signature.clone());
        if let Some(ref sf) = self.source_file {
            func_attrs.insert("source".to_string(), sf.clone());
        }
        if let Some(ref loc) = self.location {
            func_attrs.insert("start_line".to_string(), loc.range.start.line.to_string());
            func_attrs.insert("start_column".to_string(), loc.range.start.column.to_string());
            func_attrs.insert("end_line".to_string(), loc.range.end.line.to_string());
            func_attrs.insert("end_column".to_string(), loc.range.end.column.to_string());
        }
        nodes.push(FragmentNode {
            id: function_id,
            node_type: "function".to_string(),
            attributes: func_attrs,
        });

        for (bb_id, bb) in &self.blocks {
            let mut bb_attrs = HashMap::new();
            bb_attrs.insert("tool".to_string(), tool.to_string());
            bb_attrs.insert("function".to_string(), self.function_signature.clone());
            bb_attrs.insert("label".to_string(), bb.label.clone());
            if let Some(ref sf) = self.source_file {
                bb_attrs.insert("source_file".to_string(), sf.clone());
            }
            for (k, v) in &bb.attributes {
                bb_attrs.insert(k.clone(), v.clone());
            }

            let bb_global_id = next_id;
            next_id += 1;
            bb_local_to_global.insert(*bb_id, bb_global_id);
            nodes.push(FragmentNode {
                id: bb_global_id,
                node_type: "basic_block".to_string(),
                attributes: bb_attrs,
            });

            edges.push(FragmentEdge {
                from: function_id,
                to: bb_global_id,
                relation: "contains".to_string(),
                confidence: "accurate".to_string(),
                attributes: {
                    let mut a = HashMap::new();
                    a.insert("tool".to_string(), tool.to_string());
                    a
                },
            });

            if *bb_id == self.entry_bb {
                edges.push(FragmentEdge {
                    from: bb_global_id,
                    to: function_id,
                    relation: "entry_of".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("tool".to_string(), tool.to_string());
                        a
                    },
                });
            }

            let is_exit = match &bb.terminator {
                Terminator::Return(_) => true,
                Terminator::Unreachable => true,
                Terminator::Throw { .. } => true,
                _ => false,
            };
            if is_exit {
                edges.push(FragmentEdge {
                    from: bb_global_id,
                    to: function_id,
                    relation: "exit_of".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("tool".to_string(), tool.to_string());
                        a
                    },
                });
            }

            for instr in &bb.instructions {
                let instr_global_id = next_id;
                next_id += 1;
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
                for (k, v) in &instr.properties {
                    instr_attrs.insert(k.clone(), v.clone());
                }
                for (k, v) in &instr.attributes {
                    instr_attrs.insert(k.clone(), v.clone());
                }

                nodes.push(FragmentNode {
                    id: instr_global_id,
                    node_type: "instruction".to_string(),
                    attributes: instr_attrs,
                });

                edges.push(FragmentEdge {
                    from: bb_global_id,
                    to: instr_global_id,
                    relation: "contains".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("tool".to_string(), tool.to_string());
                        a
                    },
                });

                if instr.kind == InstructionKind::Call {
                    let callee = instr.properties.get("callee").cloned().unwrap_or_else(|| instr.text.clone());
                    let callee_id = next_id;
                    next_id += 1;
                    nodes.push(FragmentNode {
                        id: callee_id,
                        node_type: "function".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("name".to_string(), callee.clone());
                            a.insert("accuracy".to_string(), "may".to_string());
                            a
                        },
                    });
                    edges.push(FragmentEdge {
                        from: instr_global_id,
                        to: callee_id,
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
                        from: bb_global_id,
                        to: bb_local_to_global.get(target).copied().unwrap_or(*target as i64),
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
                        from: bb_global_id,
                        to: bb_local_to_global.get(true_bb).copied().unwrap_or(*true_bb as i64),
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
                        from: bb_global_id,
                        to: bb_local_to_global.get(false_bb).copied().unwrap_or(*false_bb as i64),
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
                            from: bb_global_id,
                            to: bb_local_to_global.get(target).copied().unwrap_or(*target as i64),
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
                            from: bb_global_id,
                            to: bb_local_to_global.get(def_target).copied().unwrap_or(*def_target as i64),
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
                        from: bb_global_id,
                        to: function_id,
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
                    let target_id = next_id;
                    next_id += 1;
                    nodes.push(FragmentNode {
                        id: target_id,
                        node_type: "function".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("name".to_string(), target.clone());
                            a.insert("accuracy".to_string(), "may".to_string());
                            a
                        },
                    });
                    edges.push(FragmentEdge {
                        from: bb_global_id,
                        to: target_id,
                        relation: "calls".to_string(),
                        confidence: "may".to_string(),
                        attributes: {
                            let mut a = HashMap::new();
                            a.insert("tool".to_string(), tool.to_string());
                            a
                        },
                    });
                    edges.push(FragmentEdge {
                        from: bb_global_id,
                        to: bb_local_to_global.get(return_bb).copied().unwrap_or(*return_bb as i64),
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
            for (k, v) in &bb.attributes {
                bb_attrs.insert(k.clone(), v.clone());
            }

            node_specs.push(NodeSpec {
                name: bb_id.to_string(),
                node_type: NodeType::new("basic_block"),
                attributes: bb_attrs,
                source_location: None,
            });

            // Function contains basic block
            edge_specs.push(EdgeSpec {
                from_name: self.function_signature.clone(),
                to_name: bb_id.to_string(),
                relation: Relation::contains(),
                confidence: Confidence::Accurate,
                provenance: provenance.clone(),
                attributes: HashMap::new(),
            });

            // Mark entry block
            if *bb_id == self.entry_bb {
                edge_specs.push(EdgeSpec {
                    from_name: bb_id.to_string(),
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
                    from_name: bb_id.to_string(),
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
                for (k, v) in &instr.attributes {
                    instr_attrs.insert(k.clone(), v.clone());
                }
                if let Some(ref sf) = self.source_file {
                    instr_attrs.insert("source_file".to_string(), sf.clone());
                }

                let source_location = instr.location.clone();

                node_specs.push(NodeSpec {
                    name: instr.id.to_string(),
                    node_type: NodeType::new("instruction"),
                    attributes: instr_attrs,
                    source_location,
                });

                edge_specs.push(EdgeSpec {
                    from_name: bb_id.to_string(),
                    to_name: instr.id.to_string(),
                    relation: Relation::contains(),
                    confidence: Confidence::Accurate,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });

                if instr.kind == InstructionKind::Call {
                    let callee = instr.properties.get("callee").cloned().unwrap_or_else(|| instr.text.clone());
                    edge_specs.push(EdgeSpec {
                        from_name: instr.id.to_string(),
                        to_name: callee,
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
                        from_name: bb_id.to_string(),
                        to_name: target.to_string(),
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
                        from_name: bb_id.to_string(),
                        to_name: true_bb.to_string(),
                        relation: Relation::cf_true(),
                        confidence: Confidence::Accurate,
                        provenance: provenance.clone(),
                        attributes: true_attrs,
                    });
                    let mut false_attrs = HashMap::new();
                    false_attrs.insert("condition".to_string(), condition.clone());
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.to_string(),
                        to_name: false_bb.to_string(),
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
                            from_name: bb_id.to_string(),
                            to_name: target.to_string(),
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
                            from_name: bb_id.to_string(),
                            to_name: def_target.to_string(),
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
                        from_name: bb_id.to_string(),
                        to_name: self.function_signature.clone(),
                        relation: Relation::throws(),
                        confidence: Confidence::May,
                        provenance: provenance.clone(),
                        attributes: attrs,
                    });
                }
                Terminator::CallReturn { target, return_bb } => {
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.to_string(),
                        to_name: target.clone(),
                        relation: Relation::calls(),
                        confidence: Confidence::May,
                        provenance: provenance.clone(),
                        attributes: HashMap::new(),
                    });
                    edge_specs.push(EdgeSpec {
                        from_name: bb_id.to_string(),
                        to_name: return_bb.to_string(),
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
    bb_counter: u64,
    instr_counter: u64,
}

impl CfgBuilderContext {
    pub fn new() -> Self {
        Self {
            bb_counter: 0,
            instr_counter: 0,
        }
    }

    pub fn next_bb_id(&mut self) -> u64 {
        let id = self.bb_counter;
        self.bb_counter += 1;
        id
    }

    pub fn next_instr_id(&mut self) -> u64 {
        let id = self.instr_counter;
        self.instr_counter += 1;
        id
    }
}
