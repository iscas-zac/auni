use aunic::graph::{Graph, NodeId, NodeType, Relation};

pub fn get_source_file(graph: &Graph, node_id: NodeId) -> String {
    if let Some(node) = graph.get_node(node_id) {
        if let Some(sf) = node.attributes.get("source_file") {
            return sf.clone();
        }
        for edge in graph.incoming_edges(node_id) {
            if edge.relation == Relation::contains() {
                let sf = get_source_file(graph, edge.from);
                if !sf.is_empty() {
                    return sf;
                }
            }
        }
    }
    String::new()
}

pub fn get_line_1indexed(graph: &Graph, node_id: NodeId) -> i32 {
    if let Some(node) = graph.get_node(node_id) {
        let line_0 = node.source_location.as_ref()
            .map(|loc| loc.range.start.line as i32)
            .unwrap_or_else(|| {
                node.attributes.get("start_line")
                    .and_then(|l| l.parse::<i32>().ok())
                    .unwrap_or(-1)
            });
        if line_0 >= 0 {
            return line_0 + 1;
        }
        for edge in graph.outgoing_edges(node_id) {
            if edge.relation == Relation::contains() {
                let child_line = get_line_1indexed(graph, edge.to);
                if child_line > 0 {
                    return child_line;
                }
            }
        }
    }
    -1
}

pub fn find_parent_method_name(graph: &Graph, node_id: NodeId) -> String {
    for edge in graph.incoming_edges(node_id) {
        if edge.relation == Relation::contains() {
            if let Some(parent) = graph.get_node(edge.from) {
                if parent.node_type.as_str() == "method" || parent.node_type.as_str() == "function" {
                    return parent.name.clone();
                }
                let grandparent = find_parent_method_name(graph, edge.from);
                if !grandparent.is_empty() {
                    return grandparent;
                }
            }
        }
    }
    String::new()
}

pub fn find_parent_method_id(graph: &Graph, node_id: NodeId) -> Option<NodeId> {
    for edge in graph.incoming_edges(node_id) {
        if edge.relation == Relation::contains() {
            if let Some(parent) = graph.get_node(edge.from) {
                if parent.node_type.as_str() == "method" || parent.node_type.as_str() == "function" {
                    return Some(edge.from);
                }
                if let Some(grandparent) = find_parent_method_id(graph, edge.from) {
                    return Some(grandparent);
                }
            }
        }
    }
    None
}

pub fn get_formal_parameters(graph: &Graph, method_id: NodeId) -> Vec<NodeId> {
    let mut params = Vec::new();
    for edge in graph.outgoing_edges(method_id) {
        if edge.relation == Relation::parameter_to() {
            params.push(edge.to);
        }
    }
    params
}

pub fn get_function_instructions(graph: &Graph, func_id: NodeId) -> Vec<aunic::graph::Node> {
    let mut instrs = Vec::new();
    let instr_type = NodeType::new("instruction");
    for edge in graph.outgoing_edges(func_id) {
        if edge.relation == Relation::contains() {
            let child = graph.get_node(edge.to);
            if let Some(child_node) = child {
                if child_node.node_type == instr_type {
                    instrs.push(child_node);
                } else {
                    collect_instructions_recursive(graph, edge.to, &mut instrs);
                }
            }
        }
    }
    instrs
}

fn collect_instructions_recursive(
    graph: &Graph,
    node_id: NodeId,
    instrs: &mut Vec<aunic::graph::Node>,
) {
    let instr_type = NodeType::new("instruction");
    for edge in graph.outgoing_edges(node_id) {
        if edge.relation == Relation::contains() {
            let child = graph.get_node(edge.to);
            if let Some(child_node) = child {
                if child_node.node_type == instr_type {
                    instrs.push(child_node);
                } else {
                    collect_instructions_recursive(graph, edge.to, instrs);
                }
            }
        }
    }
}

pub fn find_or_create_alloc_site(
    graph: &Graph,
    name: &str,
    alloc_type: &str,
    line: i32,
    method: &str,
    source_file: &str,
) -> NodeId {
    for node in graph.all_nodes() {
        if node.name == name {
            return node.id;
        }
    }

    let id = graph.create_node(NodeType::new("allocation_site"), name.to_string());
    if let Some(mut n) = graph.get_node(id) {
        n.attributes.insert("allocated_type".to_string(), alloc_type.to_string());
        n.attributes.insert("line".to_string(), line.to_string());
        n.attributes.insert("method".to_string(), method.to_string());
        n.attributes.insert("source_file".to_string(), source_file.to_string());
        graph.update_node(n);
    }
    id
}

pub fn find_callees(graph: &Graph, call_instr_id: NodeId) -> Vec<String> {
    let mut callees = Vec::new();
    for edge in graph.outgoing_edges(call_instr_id) {
        if edge.relation == Relation::calls() {
            if let Some(callee) = graph.get_node(edge.to) {
                callees.push(callee.name.clone());
            }
        }
    }
    callees
}

pub fn find_method_node_by_name(graph: &Graph, name: &str) -> Option<NodeId> {
    let method_type = NodeType::new("method");
    for node in &graph.find_nodes_by_type(&method_type) {
        if node.name == name {
            return Some(node.id);
        }
        if node.attributes.get("name").map(|s| s.as_str()) == Some(name) {
            return Some(node.id);
        }
    }
    for node in &graph.find_nodes_by_type(&method_type) {
        let node_name = node.attributes.get("name").map(|s| s.as_str()).unwrap_or(&node.name);
        if node_name.starts_with(&format!("{}(", name)) {
            return Some(node.id);
        }
    }
    let short_name = name.rsplit('.').next().unwrap_or(name);
    if short_name != name {
        for node in &graph.find_nodes_by_type(&method_type) {
            let node_short = node.attributes.get("short_name").map(|s| s.as_str())
                .or_else(|| node.attributes.get("name").map(|s| s.as_str()))
                .unwrap_or_else(|| node.name.rsplit('.').next().unwrap_or(&node.name));
            if node_short == short_name || node.name == short_name {
                return Some(node.id);
            }
        }
        for node in &graph.find_nodes_by_type(&method_type) {
            let node_name = node.attributes.get("name").map(|s| s.as_str()).unwrap_or(&node.name);
            if node_name.starts_with(&format!("{}(", short_name)) {
                return Some(node.id);
            }
        }
        for node in &graph.find_nodes_by_type(&method_type) {
            if node.attributes.get("name").map(|s| s.as_str()) == Some(short_name) {
                return Some(node.id);
            }
        }
    }
    None
}

pub fn find_callee_return_node(
    graph: &Graph,
    callee_name: &str,
) -> Option<NodeId> {
    let callee_method_id = find_method_node_by_name(graph, callee_name);
    if let Some(callee_id) = callee_method_id {
        let is_native_attr = graph.get_node(callee_id)
            .and_then(|n| n.attributes.get("is_native").cloned())
            .unwrap_or_default() == "true";
        let has_jni_edge = graph.outgoing_edges(callee_id).iter()
            .any(|e| e.relation == Relation::jni_bridge());

        if is_native_attr || has_jni_edge {
            return Some(callee_id);
        }

        let instr_type = NodeType::new("instruction");
        for instr in &graph.find_nodes_by_type(&instr_type) {
            let parent_id = find_parent_method_id(graph, instr.id);
            if let Some(parent_id) = parent_id {
                if parent_id == callee_id {
                    let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                    if kind == "return" {
                        return Some(instr.id);
                    }
                }
            }
        }
    }
    None
}

pub fn get_node_display_name(graph: &Graph, node_id: NodeId) -> String {
    if let Some(node) = graph.get_node(node_id) {
        if node.node_type.as_str() == "allocation_site" {
            return node.name.clone();
        }
        if let Some(name) = node.attributes.get("name") {
            return name.clone();
        }
        let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
        let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
        return extract_variable_name(text, kind);
    }
    "?".to_string()
}

pub fn extract_variable_name(text: &str, kind: &str) -> String {
    if kind == "assign" || kind == "return" {
        if let Some(eq_pos) = text.find('=') {
            let lhs = text[..eq_pos].trim();
            return lhs.split_whitespace().last().unwrap_or("?").to_string();
        }
    }
    if kind == "call" {
        return text.split('(').next().unwrap_or("?").to_string();
    }
    "?".to_string()
}

/// Extract variable name from instruction node, preferring pre-parsed attributes
pub fn extract_variable_name_from_node(kind: &str, attrs: &std::collections::HashMap<String, String>) -> String {
    if kind == "assign" {
        if let Some(lv) = attrs.get("lhs_var") {
            return lv.clone();
        }
    }
    if kind == "call" {
        if let Some(c) = attrs.get("callee") {
            return c.split('(').next().unwrap_or(c).to_string();
        }
    }
    // fallback
    let text = attrs.get("text").map(|s| s.as_str()).unwrap_or("");
    extract_variable_name(text, kind)
}

pub fn is_allocation_site(kind: &str, text: &str) -> bool {
    match kind {
        "assign" | "call" => {
            text.contains("new ") || text.contains("new<") ||
            text.contains("= \"") || text.contains("= \"")
        }
        "new" => true,
        _ => false,
    }
}

pub fn extract_allocated_type(kind: &str, text: &str) -> String {
    if text.contains("new ") {
        if let Some(idx) = text.find("new ") {
            let after_new = &text[idx + 4..];
            let type_name: String = after_new.chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '[' || *c == ']')
                .collect();
            return type_name;
        }
    }
    if text.contains("= \"") || text.contains("= \"") {
        return "java.lang.String".to_string();
    }
    if let Some(eq_pos) = text.find('=') {
        let lhs = text[..eq_pos].trim();
        let parts: Vec<&str> = lhs.split_whitespace().collect();
        if parts.len() >= 2 {
            let type_str = parts[parts.len() - 2];
            if type_str.contains("String") {
                return "java.lang.String".to_string();
            }
            return type_str.to_string();
        }
    }
    String::new()
}

pub fn extract_rhs_allocation_type(text: &str) -> String {
    if let Some(eq_pos) = text.find('=') {
        let rhs = text[eq_pos + 1..].trim();
        if rhs.contains("new ") {
            if let Some(idx) = rhs.find("new ") {
                let after_new = &rhs[idx + 4..];
                let type_name: String = after_new.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '[' || *c == ']')
                    .collect();
                return type_name;
            }
        }
        if rhs.starts_with('"') || rhs.starts_with('\u{201c}') {
            return "java.lang.String".to_string();
        }
    }
    String::new()
}

pub fn contains_call(text: &str) -> bool {
    text.contains('(') && text.contains(')')
}

pub fn extract_callee_names_from_text(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(eq_pos) = text.find('=') {
        let rhs = text[eq_pos + 1..].trim();
        let re = regex::Regex::new(r"(\w+)\s*\(").unwrap();
        for cap in re.captures_iter(rhs) {
            names.push(cap[1].to_string());
        }
    }
    names
}

pub fn shorten_c_func_name(name: &str) -> String {
    if let Some(pos) = name.rfind("::") {
        return name[pos + 2..].to_string();
    }
    if name.starts_with("Java_") || name.starts_with("llvm_") {
        if let Some(underscore_pos) = name.rfind('_') {
            if underscore_pos > 0 {
                let candidate = &name[underscore_pos + 1..];
                if !candidate.is_empty() && candidate.chars().next().unwrap().is_alphabetic() {
                    return candidate.to_string();
                }
            }
        }
    }
    if name.len() > 40 {
        return format!("{}...", &name[..37]);
    }
    name.to_string()
}

pub fn find_call_assign_text(graph: &Graph, call_instr_id: NodeId, call_text: &str) -> String {
    let parent_method = find_parent_method_name(graph, call_instr_id);
    let instr_type = NodeType::new("instruction");
    for node in graph.find_nodes_by_type(&instr_type) {
        let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
        if kind != "assign" {
            continue;
        }
        let node_parent = find_parent_method_name(graph, node.id);
        if node_parent != parent_method {
            continue;
        }
        let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
        if text.contains(call_text) && contains_call(text) {
            return text.to_string();
        }
    }
    call_text.to_string()
}

pub fn get_node_flowto_targets(
    graph: &Graph,
    flow_edges: &[super::FlowEdge],
    node_id: NodeId,
) -> Vec<NodeId> {
    let mut targets = Vec::new();
    for edge in graph.outgoing_edges(node_id) {
        if edge.relation == Relation::flow_to() {
            targets.push(edge.to);
        }
    }
    for fe in flow_edges {
        if fe.from == node_id {
            targets.push(fe.to);
        }
    }
    targets.sort_by_key(|id| id.0);
    targets.dedup_by_key(|id| id.0);
    targets
}

pub fn infer_argument_node(
    graph: &Graph,
    flow_edges: &[super::FlowEdge],
    call_text: &str,
    param_idx: usize,
) -> Option<NodeId> {
    if let Some(open) = call_text.find('(') {
        if let Some(close) = call_text.rfind(')') {
            let args_str = &call_text[open + 1..close];
            let args: Vec<&str> = args_str.split(',').map(|s| s.trim()).collect();
            if param_idx < args.len() {
                let arg_name = args[param_idx];

                let instr_type = NodeType::new("instruction");
                for node in &graph.find_nodes_by_type(&instr_type) {
                    let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
                    let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");

                    if kind == "assign" {
                        let var_name = node.attributes.get("lhs_var").map(|s| s.as_str()).unwrap_or_else(|| {
                            if let Some(eq_pos) = text.find('=') {
                                text[..eq_pos].trim().split_whitespace().last().unwrap_or("")
                            } else {
                                ""
                            }
                        });
                        if var_name == arg_name {
                                for fe in flow_edges {
                                    if fe.from == node.id {
                                        return Some(fe.to);
                                    }
                                }
                                for edge in graph.outgoing_edges(node.id) {
                                    if edge.relation == Relation::flow_to() {
                                        return Some(edge.to);
                                    }
                                }
                                return Some(node.id);
                            }
                    }
                }
            }
        }
    }
    None
}

pub fn infer_callee_arg_node_from_caller(
    graph: &Graph,
    flow_edges: &[super::FlowEdge],
    rhs: &str,
    param_idx: usize,
    caller_params: &[(NodeId, String)],
) -> Option<NodeId> {
    if let Some(open) = rhs.find('(') {
        if let Some(close) = rhs.rfind(')') {
            let args_str = &rhs[open + 1..close];
            let args: Vec<&str> = args_str.split(',').map(|s| s.trim()).collect();
            if param_idx < args.len() {
                let arg_name = args[param_idx];

                for &(param_id, ref param_name) in caller_params {
                    if arg_name == param_name.as_str() {
                        let targets = get_node_flowto_targets(graph, flow_edges, param_id);
                        if !targets.is_empty() {
                            return Some(targets[0]);
                        }
                        return Some(param_id);
                    }
                }

                let instr_type = NodeType::new("instruction");
                for node in &graph.find_nodes_by_type(&instr_type) {
                    let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
                    let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");

                    if kind == "assign" {
                        let var_name = node.attributes.get("lhs_var").map(|s| s.as_str()).unwrap_or_else(|| {
                            if let Some(eq_pos) = text.find('=') {
                                text[..eq_pos].trim().split_whitespace().last().unwrap_or("")
                            } else {
                                ""
                            }
                        });
                        if var_name == arg_name {
                                let targets = get_node_flowto_targets(graph, flow_edges, node.id);
                                if !targets.is_empty() {
                                    return Some(targets[0]);
                                }
                                return Some(node.id);
                            }
                    }
                }
            }
        }
    }
    None
}

pub fn function_returns_its_param(
    graph: &Graph,
    flow_edges: &[super::FlowEdge],
    func_id: NodeId,
) -> Option<usize> {
    let func_params = get_formal_parameters(graph, func_id);
    let param_names: Vec<String> = func_params.iter().map(|&pid| {
        graph.get_node(pid)
            .and_then(|n| n.attributes.get("name").cloned())
            .unwrap_or_default()
    }).collect();

    let instrs = get_function_instructions(graph, func_id);
    for instr in &instrs {
        let kind = instr.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
        let text = instr.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

        if kind == "return" {
            let return_var = instr.attributes.get("return_value").map(|s| s.as_str()).unwrap_or("").trim();

            for (idx, param_name) in param_names.iter().enumerate() {
                if return_var == param_name.as_str() {
                    return Some(idx);
                }
            }

            let return_targets = get_node_flowto_targets(graph, flow_edges, instr.id);
            for (idx, &param_id) in func_params.iter().enumerate() {
                if return_targets.contains(&param_id) {
                    return Some(idx);
                }
            }
        }
    }
    None
}

pub fn resolve_var_node(
    graph: &Graph,
    flow_edges: &[super::FlowEdge],
    var_name: &str,
    parent_method_id: NodeId,
) -> Option<NodeId> {
    let instr_type = NodeType::new("instruction");

    for instr_node in graph.find_nodes_by_type(&instr_type) {
        let instr_parent_id = find_parent_method_id(graph, instr_node.id);
        if instr_parent_id != Some(parent_method_id) {
            continue;
        }
        let kind = instr_node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
        let text = instr_node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");

        if kind == "assign" {
            let vname = instr_node.attributes.get("lhs_var").map(|s| s.as_str()).unwrap_or_else(|| {
                if let Some(eq_pos) = text.find('=') {
                    text[..eq_pos].trim().split_whitespace().last().unwrap_or("")
                } else {
                    ""
                }
            });
            if vname == var_name {
                    for fe in flow_edges {
                        if fe.from == instr_node.id {
                            return Some(fe.to);
                        }
                    }
                    for gedge in graph.outgoing_edges(instr_node.id) {
                        if gedge.relation == Relation::flow_to() {
                            return Some(gedge.to);
                        }
                    }
                    return Some(instr_node.id);
                }
        }
    }

    for edge in graph.outgoing_edges(parent_method_id) {
        if edge.relation != Relation::parameter_to() {
            continue;
        }
        if let Some(param_node) = graph.get_node(edge.to) {
            let pname = param_node.attributes.get("name").map(|s| s.as_str()).unwrap_or("");
            if pname == var_name {
                return Some(edge.to);
            }
        }
    }

    None
}
