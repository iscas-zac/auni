use aunic::graph::{Graph, NodeId, NodeType, Relation};
use super::naming::*;

pub fn jni_func_matches_java_method(
    jni_func_name: &str,
    java_method_fqn: &str,
) -> bool {
    let jni_components = match jni_func_name_to_java_fqn(jni_func_name) {
        Some(c) => c,
        None => return false,
    };

    let java_components = match split_java_fqn(java_method_fqn) {
        Some(c) => c,
        None => return false,
    };

    jni_components.package == java_components.0
        && jni_components.class_name == java_components.1
        && jni_components.method_name == java_components.2
}

pub fn find_jni_bridge_for_java_method(
    graph: &Graph,
    java_method_id: NodeId,
) -> Option<NodeId> {
    let java_method = graph.get_node(java_method_id)?;
    let java_fqn = &java_method.name;

    let func_type = NodeType::new("function");
    for func in &graph.find_nodes_by_type(&func_type) {
        if is_jni_bridge_function(&func.name) && jni_func_matches_java_method(&func.name, java_fqn) {
            return Some(func.id);
        }
    }
    None
}

pub fn find_llvm_impl_for_jni_bridge(
    graph: &Graph,
    jni_bridge_id: NodeId,
) -> Option<NodeId> {
    let jni_bridge = graph.get_node(jni_bridge_id)?;
    let jni_components = jni_func_name_to_java_fqn(&jni_bridge.name)?;

    let llvm_prefix = format!("llvm_{}", jni_components.package.replace('.', "_"));
    let llvm_suffix = format!("_{}_{}", jni_components.class_name, jni_components.method_name);

    let func_type = NodeType::new("function");
    for func in &graph.find_nodes_by_type(&func_type) {
        let func_name = func.attributes.get("name")
            .map(|s| s.as_str())
            .unwrap_or_else(|| func.name.split('(').next().unwrap_or(""));
        if func_name.starts_with(&llvm_prefix) && func_name.ends_with(&llvm_suffix) {
            return Some(func.id);
        }
    }
    None
}

pub fn find_java_method_for_jni_bridge(
    graph: &Graph,
    jni_bridge_id: NodeId,
) -> Option<NodeId> {
    let jni_bridge = graph.get_node(jni_bridge_id)?;
    let jni_components = jni_func_name_to_java_fqn(&jni_bridge.name)?;

    let method_type = NodeType::new("method");
    for method in &graph.find_nodes_by_type(&method_type) {
        let java_components = match split_java_fqn(&method.name) {
            Some(c) => c,
            None => continue,
        };

        if java_components.0 == jni_components.package
            && java_components.1 == jni_components.class_name
            && java_components.2 == jni_components.method_name
        {
            return Some(method.id);
        }
    }
    None
}

pub fn find_callee_function_by_name(
    graph: &Graph,
    callee_name: &str,
) -> Option<NodeId> {
    let func_type = NodeType::new("function");

    for node in &graph.find_nodes_by_type(&func_type) {
        if node.name == callee_name {
            return Some(node.id);
        }
        if let Some(name_attr) = node.attributes.get("name") {
            if name_attr == callee_name {
                return Some(node.id);
            }
        }
    }

    for node in &graph.find_nodes_by_type(&func_type) {
        let func_name = node.attributes.get("name")
            .map(|s| s.as_str())
            .unwrap_or_else(|| node.name.split('(').next().unwrap_or(""));
        if func_name == callee_name {
            return Some(node.id);
        }
    }

    if is_llvm_impl_function(callee_name) {
        for node in &graph.find_nodes_by_type(&func_type) {
            let func_name = node.attributes.get("name")
                .map(|s| s.as_str())
                .unwrap_or_else(|| node.name.split('(').next().unwrap_or(""));
            if is_llvm_impl_function(func_name) && func_name == callee_name {
                return Some(node.id);
            }
        }
    }

    for node in &graph.find_nodes_by_type(&func_type) {
        let func_name = node.attributes.get("name")
            .map(|s| s.as_str())
            .unwrap_or_else(|| node.name.split('(').next().unwrap_or(""));
        if !is_jni_bridge_function(func_name) && func_name.ends_with(callee_name) {
            return Some(node.id);
        }
    }

    None
}
