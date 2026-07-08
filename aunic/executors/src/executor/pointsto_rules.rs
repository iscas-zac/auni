use aunic::graph::{Graph, NodeId, NodeType, Relation, Confidence};
use crate::jni_utils::{is_jni_bridge_function, is_llvm_impl_function, find_callee_function_by_name};
use super::{FlowEdge, PointsToEdgeDetail};
use super::pointsto_helpers::*;

pub struct AnalysisContext<'a> {
    pub graph: &'a Graph,
    pub flow_edges: &'a mut Vec<FlowEdge>,
    pub details: &'a mut Vec<PointsToEdgeDetail>,
}

impl<'a> AnalysisContext<'a> {
    pub fn push_edge(&mut self, edge: FlowEdge, detail: PointsToEdgeDetail) {
        self.flow_edges.push(edge);
        self.details.push(detail);
    }
}

pub trait Rule {
    fn name(&self) -> &str;
    fn apply(&self, ctx: &mut AnalysisContext);
}

pub fn all_rules() -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(Rule1Alloc),
        Box::new(Rule2Assign),
        Box::new(Rule3ParamPass),
        Box::new(Rule4Return),
        Box::new(Rule5aCReturnToParam),
        Box::new(Rule5bCAssignReturnParam),
        Box::new(Rule5cCReturnPropagate),
        Box::new(Rule5dJniReturn),
        Box::new(Rule6JniParamPass),
        Box::new(Rule7CtoJavaParamPass),
        Box::new(Rule8CtoJavaReturn),
        Box::new(Rule9JavaReturnToParam),
    ]
}

pub struct Rule1Alloc;

impl Rule for Rule1Alloc {
    fn name(&self) -> &str { "Rule1-Alloc" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let instr_type = NodeType::new("instruction");
        let instructions = ctx.graph.find_nodes_by_type(&instr_type);

        for node in &instructions {
            let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
            let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

            if !is_allocation_site(kind, text) {
                continue;
            }
            if kind == "assign" {
                continue;
            }

            let alloc_type = extract_allocated_type(kind, text);
            if alloc_type.is_empty() {
                continue;
            }
            let line = get_line_1indexed(ctx.graph, node.id);
            let source_file = get_source_file(ctx.graph, node.id);
            let parent_method = find_parent_method_name(ctx.graph, node.id);

            let alloc_site_name = format!("alloc_{}_L{}", alloc_type, line);
            let alloc_site_id = find_or_create_alloc_site(
                ctx.graph, &alloc_site_name, &alloc_type, line, &parent_method, &source_file,
            );

            let var_name = extract_variable_name(text, kind);

            ctx.push_edge(
                FlowEdge {
                    from: node.id, to: alloc_site_id,
                    confidence: Confidence::Must,
                    rule: "Rule1-Alloc".to_string(),
                },
                PointsToEdgeDetail {
                    rule: "Rule1-Alloc".to_string(),
                    source_file: source_file.clone(),
                    source_line: line,
                    variable_name: var_name,
                    variable_kind: "变量".to_string(),
                    target_file: source_file,
                    target_line: line,
                    target_variable_name: alloc_site_name,
                    target_variable_kind: "分配点".to_string(),
                    confidence: "Must".to_string(),
                },
            );
        }
    }
}

pub struct Rule2Assign;

impl Rule for Rule2Assign {
    fn name(&self) -> &str { "Rule2-Assign" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let instr_type = NodeType::new("instruction");
        let instructions = ctx.graph.find_nodes_by_type(&instr_type);

        for node in &instructions {
            let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
            let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

            if kind != "assign" {
                continue;
            }

            let rhs_alloc_type = extract_rhs_allocation_type(text);
            if rhs_alloc_type.is_empty() {
                continue;
            }

            let line = get_line_1indexed(ctx.graph, node.id);
            let source_file = get_source_file(ctx.graph, node.id);
            let parent_method = find_parent_method_name(ctx.graph, node.id);

            let alloc_site_name = format!("alloc_{}_L{}", rhs_alloc_type, line);
            let alloc_site_id = find_or_create_alloc_site(
                ctx.graph, &alloc_site_name, &rhs_alloc_type, line, &parent_method, &source_file,
            );

            let var_name = extract_variable_name(text, kind);

            ctx.push_edge(
                FlowEdge {
                    from: node.id, to: alloc_site_id,
                    confidence: Confidence::Must,
                    rule: "Rule2-Assign".to_string(),
                },
                PointsToEdgeDetail {
                    rule: "Rule2-Assign".to_string(),
                    source_file: source_file.clone(),
                    source_line: line,
                    variable_name: var_name,
                    variable_kind: "变量".to_string(),
                    target_file: source_file,
                    target_line: line,
                    target_variable_name: alloc_site_name,
                    target_variable_kind: "分配点".to_string(),
                    confidence: "Must".to_string(),
                },
            );
        }
    }
}

pub struct Rule3ParamPass;

impl Rule for Rule3ParamPass {
    fn name(&self) -> &str { "Rule3-ParamPass" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let instr_type = NodeType::new("instruction");
        let instructions = ctx.graph.find_nodes_by_type(&instr_type);

        for node in &instructions {
            let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
            if kind != "call" {
                continue;
            }

            let call_text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

            let callee_names = find_callees(ctx.graph, node.id);
            if callee_names.is_empty() {
                continue;
            }

            let assign_text = find_call_assign_text(ctx.graph, node.id, call_text);

            for callee_name in &callee_names {
                let callee_method_id = find_method_node_by_name(ctx.graph, callee_name);
                if let Some(callee_id) = callee_method_id {
                    let formal_params = get_formal_parameters(ctx.graph, callee_id);

                    for (param_idx, param_id) in formal_params.iter().enumerate() {
                        let arg_node_id = infer_argument_node(
                            ctx.graph, ctx.flow_edges, &assign_text, param_idx,
                        );

                        if let Some(arg_id) = arg_node_id {
                            let param_name = ctx.graph.get_node(*param_id)
                                .and_then(|n| n.attributes.get("name").cloned())
                                .unwrap_or_else(|| format!("arg{}", param_idx));
                            let param_line = get_line_1indexed(ctx.graph, *param_id);
                            let param_source = get_source_file(ctx.graph, *param_id);
                            let callee_source = get_source_file(ctx.graph, callee_id);
                            let final_param_source = if param_source.is_empty() { callee_source } else { param_source };
                            let final_param_line = if param_line > 0 { param_line } else { get_line_1indexed(ctx.graph, callee_id) };

                            let arg_var_name = get_node_display_name(ctx.graph, arg_id);
                            let arg_line = get_line_1indexed(ctx.graph, arg_id);
                            let arg_source = get_source_file(ctx.graph, arg_id);

                            let short_callee = ctx.graph.get_node(callee_id)
                                .and_then(|n| n.attributes.get("short_name").cloned())
                                .unwrap_or_else(|| callee_name.rsplit('.').next().unwrap_or(callee_name).to_string());
                            ctx.push_edge(
                                FlowEdge {
                                    from: *param_id, to: arg_id,
                                    confidence: Confidence::May,
                                    rule: "Rule3-ParamPass".to_string(),
                                },
                                PointsToEdgeDetail {
                                    rule: "Rule3-ParamPass".to_string(),
                                    source_file: final_param_source,
                                    source_line: final_param_line,
                                    variable_name: format!("{}({})", short_callee, param_name),
                                    variable_kind: "形参".to_string(),
                                    target_file: arg_source,
                                    target_line: arg_line,
                                    target_variable_name: arg_var_name,
                                    target_variable_kind: "实参".to_string(),
                                    confidence: "May".to_string(),
                                },
                            );
                        }
                    }
                }
            }
        }
    }
}

pub struct Rule7CtoJavaParamPass;

impl Rule for Rule7CtoJavaParamPass {
    fn name(&self) -> &str { "Rule7-CtoJavaParamPass" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let func_type = NodeType::new("function");
        let method_type = NodeType::new("method");
        let instr_type = NodeType::new("instruction");

        let functions = ctx.graph.find_nodes_by_type(&func_type);
        let methods = ctx.graph.find_nodes_by_type(&method_type);
        let instructions = ctx.graph.find_nodes_by_type(&instr_type);

        for func in &functions {
            if !is_jni_bridge_function(&func.name) && !is_llvm_impl_function(&func.name) {
                continue;
            }

            let func_instrs: Vec<_> = instructions.iter()
                .filter(|instr| {
                    let parent = find_parent_method_name(ctx.graph, instr.id);
                    parent == func.name
                })
                .collect();

            let mut method_id_map: Vec<(String, String)> = Vec::new();
            for instr in &func_instrs {
                let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
                if let Some(name) = extract_method_name_from_getmethodid(text) {
                    let var_name = extract_methodid_var_name(text);
                    log::info!("[Rule7] GetMethodID: var={} method={}", var_name, name);
                    method_id_map.push((var_name, name));
                }
            }

            for instr in &func_instrs {
                let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

                let call_info = extract_jni_call_info(text);
                let Some((method_id_var, args)) = call_info else {
                    continue;
                };

                log::info!("[Rule7] CallXxxMethod: methodID_var={} args={:?}", method_id_var, args);

                let java_method_name = method_id_map.iter()
                    .find(|(var, _)| *var == method_id_var)
                    .map(|(_, name)| name.clone());

                let Some(java_method_name) = java_method_name else {
                    log::info!("[Rule7] No matching methodID var '{}' in map {:?}", method_id_var, method_id_map);
                    continue;
                };

                let java_method_node = methods.iter().find(|m| {
                    let short = m.attributes.get("short_name").map(|s| s.as_str()).unwrap_or_else(|| m.name.rsplit('.').next().unwrap_or(&m.name));
                    short.starts_with(&format!("{}(", java_method_name))
                });

                let Some(java_method) = java_method_node else {
                    log::info!("[Rule7] No Java method node found for name '{}'", java_method_name);
                    continue;
                };

                log::info!("[Rule7] Matched Java method: {}", java_method.name);

                let java_params = get_formal_parameters(ctx.graph, java_method.id);
                log::info!("[Rule7] Java method {} has {} params", java_method.name, java_params.len());
                for &pid in &java_params {
                    if let Some(pn) = ctx.graph.get_node(pid) {
                        let pname = pn.attributes.get("name").cloned().unwrap_or_default();
                        log::info!("[Rule7]   param node_id={} name={}", pid.0, pname);
                    }
                }
                if java_params.is_empty() {
                    continue;
                }

                for (idx, arg_name) in args.iter().enumerate() {
                    if idx >= java_params.len() {
                        break;
                    }
                    let java_param_id = java_params[idx];

                    let jni_arg_id = resolve_var_node(
                        ctx.graph, ctx.flow_edges, arg_name, func.id,
                    );

                    log::info!("[Rule7] resolve_var_node('{}', node_id={}) = {:?}", arg_name, func.id.0, jni_arg_id);

                    if let Some(arg_id) = jni_arg_id {
                        let arg_line = get_line_1indexed(ctx.graph, arg_id);
                        let java_param_line = get_line_1indexed(ctx.graph, java_param_id);
                        let arg_source = get_source_file(ctx.graph, arg_id);
                        let java_param_source = get_source_file(ctx.graph, java_param_id);
                        let short_java = java_method.attributes.get("short_name").map(|s| s.as_str()).unwrap_or_else(|| java_method.name.rsplit('.').next().unwrap_or(&java_method.name));

                        ctx.push_edge(
                            FlowEdge {
                                from: java_param_id,
                                to: arg_id,
                                confidence: Confidence::May,
                                rule: "Rule7-CtoJavaParamPass".to_string(),
                            },
                            PointsToEdgeDetail {
                                rule: "Rule7-CtoJavaParamPass".to_string(),
                                source_file: java_param_source,
                                source_line: java_param_line,
                                variable_name: format!("{}(param{})", short_java, idx),
                                variable_kind: "Java形参".to_string(),
                                target_file: arg_source,
                                target_line: arg_line,
                                target_variable_name: arg_name.clone(),
                                target_variable_kind: "JNI参数".to_string(),
                                confidence: "May".to_string(),
                            },
                        );
                    }
                }
            }
        }
    }
}

pub struct Rule8CtoJavaReturn;

impl Rule for Rule8CtoJavaReturn {
    fn name(&self) -> &str { "Rule8-CtoJavaReturn" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let func_type = NodeType::new("function");
        let method_type = NodeType::new("method");
        let instr_type = NodeType::new("instruction");

        let functions = ctx.graph.find_nodes_by_type(&func_type);
        let methods = ctx.graph.find_nodes_by_type(&method_type);
        let instructions = ctx.graph.find_nodes_by_type(&instr_type);

        for func in &functions {
            if !is_jni_bridge_function(&func.name) && !is_llvm_impl_function(&func.name) {
                continue;
            }

            let func_instrs: Vec<_> = instructions.iter()
                .filter(|instr| {
                    let parent = find_parent_method_name(ctx.graph, instr.id);
                    parent == func.name
                })
                .collect();

            let mut method_id_map: Vec<(String, String)> = Vec::new();
            for instr in &func_instrs {
                let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
                if let Some(name) = extract_method_name_from_getmethodid(text) {
                    let var_name = extract_methodid_var_name(text);
                    method_id_map.push((var_name, name));
                }
            }

            for instr in &func_instrs {
                let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

                if !text.contains("CallObjectMethod") && !text.contains("CallStaticObjectMethod") {
                    continue;
                }

                let call_info = extract_jni_call_info(text);
                let Some((method_id_var, _args)) = call_info else {
                    continue;
                };

                let java_method_name = method_id_map.iter()
                    .find(|(var, _)| *var == method_id_var)
                    .map(|(_, name)| name.clone());

                let Some(java_method_name) = java_method_name else {
                    continue;
                };

                let java_method_node = methods.iter().find(|m| {
                    let short = m.attributes.get("short_name").map(|s| s.as_str()).unwrap_or_else(|| m.name.rsplit('.').next().unwrap_or(&m.name));
                    short.starts_with(&format!("{}(", java_method_name))
                });

                let Some(java_method) = java_method_node else {
                    continue;
                };

                let java_return_node = find_callee_return_node(ctx.graph, &java_method.name);
                let Some(ret_id) = java_return_node else {
                    continue;
                };

                let lhs_var = match instr.attributes.get("lhs_var") {
                    Some(v) => v.clone(),
                    None => continue,
                };

                let assign_var_id = resolve_var_node(
                    ctx.graph, ctx.flow_edges, &lhs_var, func.id,
                );

                if let Some(assign_id) = assign_var_id {
                    let ret_line = get_line_1indexed(ctx.graph, ret_id);
                    let assign_line = get_line_1indexed(ctx.graph, assign_id);
                    let ret_source = get_source_file(ctx.graph, ret_id);
                    let assign_source = get_source_file(ctx.graph, assign_id);
                    let short_java = java_method.name.rsplit('.').next().unwrap_or(&java_method.name);

                    ctx.push_edge(
                        FlowEdge {
                            from: assign_id,
                            to: ret_id,
                            confidence: Confidence::May,
                            rule: "Rule8-CtoJavaReturn".to_string(),
                        },
                        PointsToEdgeDetail {
                            rule: "Rule8-CtoJavaReturn".to_string(),
                            source_file: assign_source,
                            source_line: assign_line,
                            variable_name: lhs_var.clone(),
                            variable_kind: "JNI局部变量".to_string(),
                            target_file: ret_source,
                            target_line: ret_line,
                            target_variable_name: format!("{}.return", short_java),
                            target_variable_kind: "Java返回值".to_string(),
                            confidence: "May".to_string(),
                        },
                    );
                }
            }
        }
    }
}

fn extract_method_name_from_getmethodid(text: &str) -> Option<String> {
    if !text.contains("GetMethodID") && !text.contains("GetStaticMethodID") {
        return None;
    }
    let re = regex::Regex::new(r#"(?:Get|GetStatic)MethodID\s*\([^,]*,\s*[^,]*,\s*"([^"]+)""#).ok()?;
    re.captures(text).map(|cap| cap[1].to_string())
}

fn extract_methodid_var_name(text: &str) -> String {
    if let Some(eq_pos) = text.find('=') {
        let lhs = text[..eq_pos].trim();
        lhs.split_whitespace().last().unwrap_or(lhs).to_string()
    } else {
        "methodID".to_string()
    }
}

fn extract_jni_call_info(text: &str) -> Option<(String, Vec<String>)> {
    let call_types = [
        "CallVoidMethod", "CallObjectMethod", "CallBooleanMethod",
        "CallIntMethod", "CallStaticVoidMethod", "CallStaticObjectMethod",
    ];
    let found = call_types.iter().find(|&&ct| text.contains(ct))?;
    let start = text.find(*found)?;
    let rest = &text[start..];
    let open = rest.find('(')?;
    let close = rest.rfind(')')?;
    let inner = &rest[open + 1..close];
    let parts: Vec<&str> = inner.split(',').map(|s| s.trim()).collect();
    if parts.len() < 3 {
        return None;
    }
    let method_id_var = parts[2].to_string();
    let args: Vec<String> = parts[3..].iter().map(|s| s.to_string()).collect();
    Some((method_id_var, args))
}

pub struct Rule4Return;

impl Rule for Rule4Return {
    fn name(&self) -> &str { "Rule4-Return" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let instr_type = NodeType::new("instruction");
        let instructions = ctx.graph.find_nodes_by_type(&instr_type);

        for node in &instructions {
            let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
            let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

            if kind != "assign" || !contains_call(text) {
                continue;
            }

            let callee_names_from_graph = find_callees(ctx.graph, node.id);
            let callee_from_attr = node.attributes.get("callee").cloned();
            let callee_names_from_text = callee_from_attr.map(|c| vec![c]).unwrap_or_else(|| extract_callee_names_from_text(text));
            let callee_names = if !callee_names_from_graph.is_empty() {
                callee_names_from_graph
            } else if !callee_names_from_text.is_empty() {
                callee_names_from_text
            } else {
                continue;
            };

            let line = get_line_1indexed(ctx.graph, node.id);
            let source_file = get_source_file(ctx.graph, node.id);
            let var_name = extract_variable_name(text, kind);

            for callee_name in &callee_names {
                let return_node_id = find_callee_return_node(ctx.graph, callee_name);

                if let Some(ret_id) = return_node_id {
                    let ret_var_name = get_node_display_name(ctx.graph, ret_id);
                    let ret_line = get_line_1indexed(ctx.graph, ret_id);
                    let ret_source = get_source_file(ctx.graph, ret_id);

                    ctx.push_edge(
                        FlowEdge {
                            from: node.id, to: ret_id,
                            confidence: Confidence::May,
                            rule: "Rule4-Return".to_string(),
                        },
                        PointsToEdgeDetail {
                            rule: "Rule4-Return".to_string(),
                            source_file: source_file.clone(),
                            source_line: line,
                            variable_name: var_name.clone(),
                            variable_kind: "变量".to_string(),
                            target_file: ret_source,
                            target_line: ret_line,
                            target_variable_name: ret_var_name,
                            target_variable_kind: "返回值".to_string(),
                            confidence: "May".to_string(),
                        },
                    );
                }
            }
        }
    }
}

pub struct Rule5aCReturnToParam;

impl Rule for Rule5aCReturnToParam {
    fn name(&self) -> &str { "Rule5a-CReturnToParam" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let func_type = NodeType::new("function");
        let functions = ctx.graph.find_nodes_by_type(&func_type);

        for func in &functions {
            let func_name_short = shorten_c_func_name(&func.name);
            let func_params = get_formal_parameters(ctx.graph, func.id);
            let param_names: Vec<(NodeId, String)> = func_params.iter().map(|&pid| {
                let pname = ctx.graph.get_node(pid)
                    .and_then(|n| n.attributes.get("name").cloned())
                    .unwrap_or_default();
                (pid, pname)
            }).collect();

            let func_instrs = get_function_instructions(ctx.graph, func.id);
            for instr in &func_instrs {
                let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");

                if kind != "return" {
                    continue;
                }

                let return_var = instr.attributes.get("return_value").map(|s| s.as_str()).unwrap_or("").trim();

                if return_var.is_empty() {
                    continue;
                }

                for &(param_id, ref param_name) in &param_names {
                    if return_var == param_name.as_str() {
                        let instr_line = get_line_1indexed(ctx.graph, instr.id);
                        let instr_source = get_source_file(ctx.graph, instr.id);
                        let param_line = get_line_1indexed(ctx.graph, param_id);
                        let param_source = get_source_file(ctx.graph, param_id);
                        let func_source = get_source_file(ctx.graph, func.id);

                        ctx.push_edge(
                            FlowEdge {
                                from: instr.id, to: param_id,
                                confidence: Confidence::May,
                                rule: "Rule5a-CReturnToParam".to_string(),
                            },
                            PointsToEdgeDetail {
                                rule: "Rule5a-CReturnToParam".to_string(),
                                source_file: instr_source,
                                source_line: instr_line,
                                variable_name: format!("{}.return({})", func_name_short, return_var),
                                variable_kind: "C函数返回值".to_string(),
                                target_file: if param_source.is_empty() { func_source } else { param_source },
                                target_line: if param_line > 0 { param_line } else { get_line_1indexed(ctx.graph, func.id) },
                                target_variable_name: format!("参数{}", param_name),
                                target_variable_kind: "参数".to_string(),
                                confidence: "May".to_string(),
                            },
                        );
                    }
                }
            }
        }
    }
}

pub struct Rule5bCAssignReturnParam;

impl Rule for Rule5bCAssignReturnParam {
    fn name(&self) -> &str { "Rule5b-CAssignReturnParam" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let func_type = NodeType::new("function");
        let functions = ctx.graph.find_nodes_by_type(&func_type);

        for func in &functions {
            let func_name_short = shorten_c_func_name(&func.name);
            let func_params = get_formal_parameters(ctx.graph, func.id);
            let param_names: Vec<(NodeId, String)> = func_params.iter().map(|&pid| {
                let pname = ctx.graph.get_node(pid)
                    .and_then(|n| n.attributes.get("name").cloned())
                    .unwrap_or_default();
                (pid, pname)
            }).collect();

            let func_instrs = get_function_instructions(ctx.graph, func.id);
            for instr in &func_instrs {
                let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

                if kind != "assign" || !contains_call(text) {
                    continue;
                }

                let lhs_var = match instr.attributes.get("lhs_var") {
                    Some(v) => v.clone(),
                    None => continue,
                };
                let rhs = text.find('=').map(|pos| text[pos + 1..].trim()).unwrap_or("");

                let callee_from_attr = instr.attributes.get("callee").cloned();
                let callee_names_in_text = callee_from_attr.map(|c| vec![c]).unwrap_or_else(|| extract_callee_names_from_text(text));
                for callee_name in &callee_names_in_text {
                        let callee_func_id = find_callee_function_by_name(ctx.graph, callee_name);
                        if let Some(cfid) = callee_func_id {
                            let callee_returns_param = function_returns_its_param(
                                ctx.graph, ctx.flow_edges, cfid,
                            );
                            if let Some(returned_param_idx) = callee_returns_param {
                                let callee_params = get_formal_parameters(ctx.graph, cfid);
                                if returned_param_idx < callee_params.len() {
                                    let callee_param_id = callee_params[returned_param_idx];

                                    let arg_node_id = infer_callee_arg_node_from_caller(
                                        ctx.graph, ctx.flow_edges, rhs,
                                        returned_param_idx, &param_names,
                                    );

                                    if let Some(arg_id) = arg_node_id {
                                        let instr_line = get_line_1indexed(ctx.graph, instr.id);
                                        let instr_source = get_source_file(ctx.graph, instr.id);
                                        let arg_var_name = get_node_display_name(ctx.graph, arg_id);
                                        let arg_line = get_line_1indexed(ctx.graph, arg_id);
                                        let arg_source = get_source_file(ctx.graph, arg_id);

                                        ctx.push_edge(
                                            FlowEdge {
                                                from: instr.id, to: arg_id,
                                                confidence: Confidence::May,
                                                rule: "Rule5b-CAssignReturnParam".to_string(),
                                            },
                                            PointsToEdgeDetail {
                                                rule: "Rule5b-CAssignReturnParam".to_string(),
                                                source_file: instr_source.clone(),
                                                source_line: instr_line,
                                                variable_name: format!("{}.{}", func_name_short, lhs_var),
                                                variable_kind: "C变量".to_string(),
                                                target_file: arg_source,
                                                target_line: arg_line,
                                                target_variable_name: arg_var_name,
                                                target_variable_kind: "实参".to_string(),
                                                confidence: "May".to_string(),
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
            }
        }
    }
}

pub struct Rule5cCReturnPropagate;

impl Rule for Rule5cCReturnPropagate {
    fn name(&self) -> &str { "Rule5c-CReturnPropagate" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let func_type = NodeType::new("function");
        let functions = ctx.graph.find_nodes_by_type(&func_type);

        for func in &functions {
            let func_name_short = shorten_c_func_name(&func.name);
            let func_instrs = get_function_instructions(ctx.graph, func.id);

            for instr in &func_instrs {
                let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");

                if kind != "return" {
                    continue;
                }

                let return_var = instr.attributes.get("return_value").map(|s| s.as_str()).unwrap_or("").trim();

                if return_var.is_empty() {
                    continue;
                }

                for other_instr in &func_instrs {
                    let other_kind = other_instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                    let other_text = other_instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

                    if other_kind != "assign" {
                        continue;
                    }

                    let lhs_var = other_instr.attributes.get("lhs_var").map(|s| s.as_str()).unwrap_or("");
                    if lhs_var == return_var {
                            let instr_line = get_line_1indexed(ctx.graph, instr.id);
                            let instr_source = get_source_file(ctx.graph, instr.id);
                            let other_line = get_line_1indexed(ctx.graph, other_instr.id);
                            let other_source = get_source_file(ctx.graph, other_instr.id);
                            let lhs_display = lhs_var.to_string();

                            ctx.push_edge(
                                FlowEdge {
                                    from: instr.id, to: other_instr.id,
                                    confidence: Confidence::May,
                                    rule: "Rule5c-CReturnPropagate".to_string(),
                                },
                                PointsToEdgeDetail {
                                    rule: "Rule5c-CReturnPropagate".to_string(),
                                    source_file: instr_source,
                                    source_line: instr_line,
                                    variable_name: format!("{}.return({})", func_name_short, return_var),
                                    variable_kind: "C函数返回值".to_string(),
                                    target_file: other_source,
                                    target_line: other_line,
                                    target_variable_name: lhs_display,
                                    target_variable_kind: "C变量".to_string(),
                                    confidence: "May".to_string(),
                                },
                            );
                        }
                }
            }
        }
    }
}

pub struct Rule5dJniReturn;

impl Rule for Rule5dJniReturn {
    fn name(&self) -> &str { "Rule5d-JNIReturn" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let method_type = NodeType::new("method");
        let methods = ctx.graph.find_nodes_by_type(&method_type);

        for node in &methods {
            let is_native_attr = node.attributes.get("is_native")
                .map(|s| s == "true")
                .unwrap_or(false);
            let has_jni_edge = ctx.graph.outgoing_edges(node.id).iter()
                .any(|e| e.relation == Relation::jni_bridge());
            if !is_native_attr && !has_jni_edge {
                continue;
            }

            let source_file = get_source_file(ctx.graph, node.id);
            let method_line = get_line_1indexed(ctx.graph, node.id);
            let short_method_name = node.attributes.get("short_name").map(|s| s.as_str()).unwrap_or_else(|| node.name.rsplit('.').next().unwrap_or(&node.name));

            for edge in ctx.graph.outgoing_edges(node.id) {
                if edge.relation != Relation::jni_bridge() {
                    continue;
                }

                if let Some(jni_bridge) = ctx.graph.get_node(edge.to) {
                    if jni_bridge.node_type.as_str() != "function" {
                        continue;
                    }

                    let jni_bridge_instrs = get_function_instructions(ctx.graph, jni_bridge.id);
                    for instr in &jni_bridge_instrs {
                        let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                        if kind == "return" {
                            let instr_line = get_line_1indexed(ctx.graph, instr.id);
                            let instr_source = get_source_file(ctx.graph, instr.id);

                            ctx.push_edge(
                                FlowEdge {
                                    from: node.id, to: instr.id,
                                    confidence: Confidence::May,
                                    rule: "Rule5d-JNIReturn".to_string(),
                                },
                                PointsToEdgeDetail {
                                    rule: "Rule5d-JNIReturn".to_string(),
                                    source_file: source_file.clone(),
                                    source_line: method_line,
                                    variable_name: short_method_name.to_string(),
                                    variable_kind: "native方法返回值".to_string(),
                                    target_file: instr_source,
                                    target_line: instr_line,
                                    target_variable_name: format!("{}.return", shorten_c_func_name(&jni_bridge.name)),
                                    target_variable_kind: "JNI桥接返回值".to_string(),
                                    confidence: "May".to_string(),
                                },
                            );
                        }
                    }

                    for jni_edge in ctx.graph.outgoing_edges(jni_bridge.id) {
                        if jni_edge.relation != Relation::jni_bridge() {
                            continue;
                        }
                        if let Some(c_impl) = ctx.graph.get_node(jni_edge.to) {
                            if c_impl.node_type.as_str() != "function" {
                                continue;
                            }
                            let c_impl_instrs = get_function_instructions(ctx.graph, c_impl.id);
                            for instr in &c_impl_instrs {
                                let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                                if kind == "return" {
                                    let instr_line = get_line_1indexed(ctx.graph, instr.id);
                                    let instr_source = get_source_file(ctx.graph, instr.id);

                                    ctx.push_edge(
                                        FlowEdge {
                                            from: node.id, to: instr.id,
                                            confidence: Confidence::May,
                                            rule: "Rule5d-JNIReturn".to_string(),
                                        },
                                        PointsToEdgeDetail {
                                            rule: "Rule5d-JNIReturn".to_string(),
                                            source_file: source_file.clone(),
                                            source_line: method_line,
                                            variable_name: short_method_name.to_string(),
                                            variable_kind: "native方法返回值".to_string(),
                                            target_file: instr_source,
                                            target_line: instr_line,
                                            target_variable_name: format!("{}.return", shorten_c_func_name(&c_impl.name)),
                                            target_variable_kind: "C实现返回值".to_string(),
                                            confidence: "May".to_string(),
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub struct Rule6JniParamPass;

impl Rule for Rule6JniParamPass {
    fn name(&self) -> &str { "Rule6-JNIParamPass" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let method_type = NodeType::new("method");
        let methods = ctx.graph.find_nodes_by_type(&method_type);

        for node in &methods {
            let is_native_attr = node.attributes.get("is_native")
                .map(|s| s == "true")
                .unwrap_or(false);
            let has_jni_edge = ctx.graph.outgoing_edges(node.id).iter()
                .any(|e| e.relation == Relation::jni_bridge());
            if !is_native_attr && !has_jni_edge {
                continue;
            }

            log::info!("[Rule6] Processing native method: {} (is_native={}, has_jni_edge={})", node.name, is_native_attr, has_jni_edge);

            let short_name = node.attributes.get("short_name").map(|s| s.as_str())
                .unwrap_or_else(|| node.name.rsplit('.').next().unwrap_or(&node.name))
                .split('(').next().unwrap_or(&node.name);

            let mut java_call_sites: Vec<(NodeId, String, String)> = Vec::new();
            let instr_type = NodeType::new("instruction");
            for instr in ctx.graph.find_nodes_by_type(&instr_type) {
                let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

                let has_calls_edge = ctx.graph.outgoing_edges(instr.id).iter()
                    .any(|e| e.relation == Relation::calls() && e.to == node.id);

                if kind == "assign" {
                    if !contains_call(text) {
                        continue;
                    }
                    if !text.contains(short_name) {
                        continue;
                    }
                    let sibling_has_calls = if !has_calls_edge {
                        let parent = find_parent_method_name(ctx.graph, instr.id);
                        ctx.graph.find_nodes_by_type(&instr_type).iter()
                            .filter(|n| n.attributes.get("kind").map(|s| s.as_str()) == Some("call"))
                            .any(|n| {
                                find_parent_method_name(ctx.graph, n.id) == parent &&
                                ctx.graph.outgoing_edges(n.id).iter()
                                    .any(|e| e.relation == Relation::calls() && e.to == node.id)
                            })
                    } else {
                        true
                    };

                    if sibling_has_calls {
                        if instr.attributes.get("lhs_var").is_some() {
                            let rhs = text.find('=').map(|pos| text[pos + 1..].trim().to_string()).unwrap_or_default();
                            java_call_sites.push((instr.id, text.to_string(), rhs));
                        }
                    }
                } else if kind == "call" {
                    if !has_calls_edge {
                        continue;
                    }
                    if !text.contains(short_name) {
                        continue;
                    }
                    log::info!("[Rule6] Found call instruction: id={} text={} has_calls_edge={}", instr.id.0, text, has_calls_edge);
                    java_call_sites.push((instr.id, text.to_string(), text.to_string()));
                }
            }

            if java_call_sites.is_empty() {
                log::info!("[Rule6] No Java call sites found for native method: {}", node.name);
                continue;
            }

            for edge in ctx.graph.outgoing_edges(node.id) {
                if edge.relation != Relation::jni_bridge() {
                    continue;
                }
                if let Some(jni_bridge) = ctx.graph.get_node(edge.to) {
                    if jni_bridge.node_type.as_str() != "function" {
                        continue;
                    }

                    let jni_params = get_formal_parameters(ctx.graph, jni_bridge.id);
                    let user_param_start = jni_params.iter().position(|&pid| {
                        let ptype = ctx.graph.get_node(pid)
                            .and_then(|n| n.attributes.get("type").cloned())
                            .unwrap_or_default();
                        let pname = ctx.graph.get_node(pid)
                            .and_then(|n| n.attributes.get("name").cloned())
                            .unwrap_or_default();
                        !ptype.starts_with("JNIEnv") && pname != "jThis" && pname != "env"
                    }).unwrap_or(jni_params.len().saturating_sub(1));

                    let user_params: Vec<NodeId> = if user_param_start < jni_params.len() {
                        jni_params[user_param_start..].to_vec()
                    } else {
                        vec![]
                    };

                    for (assign_id, _full_text, rhs) in &java_call_sites {
                        let parent_method_id = find_parent_method_id(ctx.graph, *assign_id);
                        let Some(parent_method_id) = parent_method_id else {
                            continue;
                        };

                        if let Some(open) = rhs.find('(') {
                            if let Some(close) = rhs.rfind(')') {
                                let args_str = &rhs[open + 1..close];
                                let java_args: Vec<&str> = args_str.split(',')
                                    .map(|s| s.trim())
                                    .collect();

                                for (param_idx, &jni_param_id) in user_params.iter().enumerate() {
                                    if param_idx >= java_args.len() {
                                        break;
                                    }
                                    let arg_name = java_args[param_idx];

                                    let jni_param_name = ctx.graph.get_node(jni_param_id)
                                        .and_then(|n| n.attributes.get("name").cloned())
                                        .unwrap_or_else(|| format!("param{}", param_idx));
                                    let jni_param_line = get_line_1indexed(ctx.graph, jni_param_id);
                                    let jni_param_source = get_source_file(ctx.graph, jni_param_id);
                                    let jni_bridge_source = get_source_file(ctx.graph, jni_bridge.id);

                                    let arg_node_id = resolve_var_node(
                                        ctx.graph, ctx.flow_edges, arg_name, parent_method_id,
                                    );

                                    if let Some(arg_id) = arg_node_id {
                                        let arg_var_name = get_node_display_name(ctx.graph, arg_id);
                                        let arg_line = get_line_1indexed(ctx.graph, arg_id);
                                        let arg_source = get_source_file(ctx.graph, arg_id);
                                        let short_method = node.attributes.get("short_name").map(|s| s.as_str()).unwrap_or_else(|| node.name.rsplit('.').next().unwrap_or(&node.name));

                                        ctx.push_edge(
                                            FlowEdge {
                                                from: jni_param_id, to: arg_id,
                                                confidence: Confidence::May,
                                                rule: "Rule6-JNIParamPass".to_string(),
                                            },
                                            PointsToEdgeDetail {
                                                rule: "Rule6-JNIParamPass".to_string(),
                                                source_file: if jni_param_source.is_empty() { jni_bridge_source.clone() } else { jni_param_source },
                                                source_line: if jni_param_line > 0 { jni_param_line } else { get_line_1indexed(ctx.graph, jni_bridge.id) },
                                                variable_name: format!("{}({})", short_method, jni_param_name),
                                                variable_kind: "JNI桥接参数".to_string(),
                                                target_file: arg_source,
                                                target_line: arg_line,
                                                target_variable_name: arg_var_name,
                                                target_variable_kind: "Java实参".to_string(),
                                                confidence: "May".to_string(),
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Rule9-JavaReturnToParam: For Java methods that return one of their formal parameters,
/// create a flow_to edge from the return instruction to the parameter node.
/// This enables context-insensitive propagation: if `myReturningJavaFunction(x) { return x; }`,
/// then the return value points to whatever the parameter points to.
pub struct Rule9JavaReturnToParam;

impl Rule for Rule9JavaReturnToParam {
    fn name(&self) -> &str { "Rule9-JavaReturnToParam" }

    fn apply(&self, ctx: &mut AnalysisContext) {
        let method_type = NodeType::new("method");
        let instr_type = NodeType::new("instruction");

        let methods = ctx.graph.find_nodes_by_type(&method_type);

        for method in &methods {
            let method_params = get_formal_parameters(ctx.graph, method.id);
            if method_params.is_empty() {
                continue;
            }

            let param_names: Vec<(NodeId, String)> = method_params.iter().map(|&pid| {
                let pname = ctx.graph.get_node(pid)
                    .and_then(|n| n.attributes.get("name").cloned())
                    .unwrap_or_default();
                (pid, pname)
            }).collect();

            let method_instrs: Vec<_> = ctx.graph.find_nodes_by_type(&instr_type).iter()
                .filter(|instr| {
                    let parent = find_parent_method_name(ctx.graph, instr.id);
                    parent == method.name
                })
                .cloned()
                .collect();

            for instr in &method_instrs {
                let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");

                if kind != "return" {
                    continue;
                }

                let return_var = instr.attributes.get("return_value").map(|s| s.as_str()).unwrap_or("").trim();

                if return_var.is_empty() {
                    continue;
                }

                for &(param_id, ref param_name) in &param_names {
                    if return_var == param_name.as_str() {
                        let instr_line = get_line_1indexed(ctx.graph, instr.id);
                        let instr_source = get_source_file(ctx.graph, instr.id);
                        let param_line = get_line_1indexed(ctx.graph, param_id);
                        let param_source = get_source_file(ctx.graph, param_id);
                        let method_source = get_source_file(ctx.graph, method.id);
                        let short_method = method.attributes.get("short_name").map(|s| s.as_str()).unwrap_or_else(|| method.name.rsplit('.').next().unwrap_or(&method.name));

                        ctx.push_edge(
                            FlowEdge {
                                from: instr.id, to: param_id,
                                confidence: Confidence::May,
                                rule: "Rule9-JavaReturnToParam".to_string(),
                            },
                            PointsToEdgeDetail {
                                rule: "Rule9-JavaReturnToParam".to_string(),
                                source_file: instr_source,
                                source_line: instr_line,
                                variable_name: format!("{}.return({})", short_method, return_var),
                                variable_kind: "Java方法返回值".to_string(),
                                target_file: if param_source.is_empty() { method_source } else { param_source },
                                target_line: if param_line > 0 { param_line } else { get_line_1indexed(ctx.graph, method.id) },
                                target_variable_name: format!("参数{}", param_name),
                                target_variable_kind: "Java形参".to_string(),
                                confidence: "May".to_string(),
                            },
                        );
                    }
                }
            }
        }
    }
}
