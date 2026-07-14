use tree_sitter::{Parser, Node};
use aunic::graph::{Graph, NodeId, NodeType, Relation, Confidence, Provenance};
use aunic::location::{FileId, FilePosition, TextRange, TextPosition};
use aunic::orchestrator::{FragmentNode, FragmentEdge, NodeSpec, EdgeSpec};
use std::path::PathBuf;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct CFunctionInfo {
    pub name: String,
    pub signature: String,
    pub return_type: String,
    pub parameters: Vec<CParameterInfo>,
    pub is_static: bool,
    pub location: FilePosition,
    pub calls: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CParameterInfo {
    pub name: String,
    pub param_type: String,
}

#[derive(Debug, Clone)]
pub struct CClassInfo {
    pub name: String,
    pub methods: Vec<CFunctionInfo>,
    pub fields: Vec<CFieldInfo>,
    pub location: FilePosition,
}

#[derive(Debug, Clone)]
pub struct CFieldInfo {
    pub name: String,
    pub field_type: String,
    pub location: FilePosition,
}

pub struct CppSourceAnalyzer {
    c_parser: Parser,
    cpp_parser: Parser,
}

impl CppSourceAnalyzer {
    pub fn new() -> Self {
        let mut c_parser = Parser::new();
        c_parser
            .set_language(&tree_sitter_c::LANGUAGE.into())
            .expect("Error loading C grammar");

        let mut cpp_parser = Parser::new();
        cpp_parser
            .set_language(&tree_sitter_cpp::LANGUAGE.into())
            .expect("Error loading C++ grammar");

        Self { c_parser, cpp_parser }
    }

    pub fn parse_c_file(
        &mut self,
        source_code: &str,
        file_id: FileId,
        graph: &Graph,
    ) -> Result<Vec<CFunctionInfo>, String> {
        let tree = self.c_parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse C source code".to_string())?;

        let root_node = tree.root_node();

        let mut functions = Vec::new();
        self.extract_c_functions(root_node, source_code, file_id, graph, &mut functions);
        Ok(functions)
    }

    pub fn parse_cpp_file(
        &mut self,
        source_code: &str,
        file_id: FileId,
        graph: &Graph,
    ) -> Result<Vec<CFunctionInfo>, String> {
        let tree = self.cpp_parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse C++ source code".to_string())?;

        let root_node = tree.root_node();

        let mut functions = Vec::new();
        self.extract_cpp_functions(root_node, source_code, file_id, graph, &mut functions);
        Ok(functions)
    }

    pub fn parse_c_to_fragments(
        &mut self,
        source_code: &str,
        trace_id: &str,
    ) -> Result<(Vec<FragmentNode>, Vec<FragmentEdge>), String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "parse_c_to_fragments({}B)", source_code.len()
        ));
        let tree = self.c_parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse C source code".to_string())?;

        let root_node = tree.root_node();
        let mut functions = Vec::new();
        let file_id = FileId(0);
        let graph = Graph::new();
        self.extract_c_functions(root_node, source_code, file_id, &graph, &mut functions);

        Ok(Self::functions_to_fragments(&functions, trace_id, "treesitter-c"))
    }

    pub fn parse_cpp_to_fragments(
        &mut self,
        source_code: &str,
        trace_id: &str,
    ) -> Result<(Vec<FragmentNode>, Vec<FragmentEdge>), String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "parse_cpp_to_fragments({}B)", source_code.len()
        ));
        let tree = self.cpp_parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse C++ source code".to_string())?;

        let root_node = tree.root_node();
        let mut functions = Vec::new();
        let file_id = FileId(0);
        let graph = Graph::new();
        self.extract_cpp_functions(root_node, source_code, file_id, &graph, &mut functions);

        Ok(Self::functions_to_fragments(&functions, trace_id, "treesitter-cpp"))
    }

    pub fn parse_c_to_specs(
        &mut self,
        source_code: &str,
        trace_id: &str,
    ) -> Result<(Vec<NodeSpec>, Vec<EdgeSpec>), String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "parse_c_to_specs({}B)", source_code.len()
        ));
        let tree = self.c_parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse C source code".to_string())?;

        let root_node = tree.root_node();
        let mut functions = Vec::new();
        let file_id = FileId(0);
        let graph = Graph::new();
        self.extract_c_functions(root_node, source_code, file_id, &graph, &mut functions);

        Ok(Self::functions_to_specs(&functions, trace_id, "treesitter-c"))
    }

    pub fn parse_cpp_to_specs(
        &mut self,
        source_code: &str,
        trace_id: &str,
    ) -> Result<(Vec<NodeSpec>, Vec<EdgeSpec>), String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "parse_cpp_to_specs({}B)", source_code.len()
        ));
        let tree = self.cpp_parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse C++ source code".to_string())?;

        let root_node = tree.root_node();
        let mut functions = Vec::new();
        let file_id = FileId(0);
        let graph = Graph::new();
        self.extract_cpp_functions(root_node, source_code, file_id, &graph, &mut functions);

        Ok(Self::functions_to_specs(&functions, trace_id, "treesitter-cpp"))
    }

    fn functions_to_fragments(
        functions: &[CFunctionInfo],
        trace_id: &str,
        tool: &str,
    ) -> (Vec<FragmentNode>, Vec<FragmentEdge>) {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();

        let mut next_id: i64 = 0;

        for func in functions {
            let func_id = next_id;
            next_id += 1;
            let mut node_attrs = HashMap::new();
            node_attrs.insert("tool".to_string(), tool.to_string());
            node_attrs.insert("return_type".to_string(), func.return_type.clone());

            nodes.push(FragmentNode {
                id: func_id,
                node_type: "function".to_string(),
                attributes: node_attrs,
            });

            for (_idx, _param) in func.parameters.iter().enumerate() {
                let param_id = next_id;
                next_id += 1;
                let mut param_attrs = HashMap::new();
                param_attrs.insert("tool".to_string(), tool.to_string());

                nodes.push(FragmentNode {
                    id: param_id,
                    node_type: "parameter".to_string(),
                    attributes: param_attrs,
                });

                let mut edge_attrs = HashMap::new();
                edge_attrs.insert("tool".to_string(), tool.to_string());

                edges.push(FragmentEdge {
                    from: func_id,
                    to: param_id,
                    relation: "parameter_to".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: edge_attrs,
                });
            }

            for _called_name in &func.calls {
                let called_id = next_id;
                next_id += 1;
                let mut call_attrs = HashMap::new();
                call_attrs.insert("tool".to_string(), tool.to_string());

                nodes.push(FragmentNode {
                    id: called_id,
                    node_type: "function".to_string(),
                    attributes: {
                        let mut a = HashMap::new();
                        a.insert("name".to_string(), _called_name.clone());
                        a.insert("accuracy".to_string(), "may".to_string());
                        a
                    },
                });

                edges.push(FragmentEdge {
                    from: func_id,
                    to: called_id,
                    relation: "calls".to_string(),
                    confidence: "may".to_string(),
                    attributes: call_attrs,
                });
            }
        }

        (nodes, edges)
    }

    fn functions_to_specs(
        functions: &[CFunctionInfo],
        trace_id: &str,
        tool: &str,
    ) -> (Vec<NodeSpec>, Vec<EdgeSpec>) {
        let mut node_specs = Vec::new();
        let mut edge_specs = Vec::new();
        let provenance = Provenance::new(tool, "", trace_id);

        for func in functions {
            let mut node_attrs = HashMap::new();
            node_attrs.insert("tool".to_string(), tool.to_string());
            node_attrs.insert("return_type".to_string(), func.return_type.clone());
            let short_name = func.signature.rsplit('.').next().unwrap_or(&func.signature).to_string();
            node_attrs.insert("short_name".to_string(), short_name);

            node_specs.push(NodeSpec {
                name: func.signature.clone(),
                node_type: NodeType::new("function"),
                attributes: node_attrs,
                source_location: None,
            });

            for (idx, param) in func.parameters.iter().enumerate() {
                let param_id = format!("{}#{}:{}", func.signature, idx, param.param_type);
                let mut param_attrs = HashMap::new();
                param_attrs.insert("tool".to_string(), tool.to_string());

                node_specs.push(NodeSpec {
                    name: param_id.clone(),
                    node_type: NodeType::new("parameter"),
                    attributes: param_attrs,
                    source_location: None,
                });

                edge_specs.push(EdgeSpec {
                    from_name: func.signature.clone(),
                    to_name: param_id,
                    relation: Relation::parameter_to(),
                    confidence: Confidence::Accurate,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });
            }

            for called_name in &func.calls {
                edge_specs.push(EdgeSpec {
                    from_name: func.signature.clone(),
                    to_name: called_name.clone(),
                    relation: Relation::calls(),
                    confidence: Confidence::May,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });
            }
        }

        (node_specs, edge_specs)
    }

    fn build_jni_return_type_map(
        &self,
        root_node: Node,
        source_code: &str,
    ) -> HashMap<usize, String> {
        let mut jni_return_types = HashMap::new();
        let mut prev_declaration_end: Option<usize> = None;
        let mut prev_declaration_return_type: Option<String> = None;

        let mut cursor = root_node.walk();
        for child in root_node.children(&mut cursor) {
            if child.kind() == "declaration" {
                let mut type_parts: Vec<String> = Vec::new();
                let mut has_identifier = false;
                let mut identifier_text = String::new();
                let mut decl_cursor = child.walk();
                for decl_child in child.children(&mut decl_cursor) {
                    match decl_child.kind() {
                        "type_identifier" | "primitive_type" | "sized_type_specifier" => {
                            if let Ok(text) = decl_child.utf8_text(source_code.as_bytes()) {
                                type_parts.push(text.to_string());
                            }
                        }
                        "identifier" => {
                            if let Ok(text) = decl_child.utf8_text(source_code.as_bytes()) {
                                has_identifier = true;
                                identifier_text = text.to_string();
                            }
                        }
                        _ => {}
                    }
                }

                if has_identifier {
                    prev_declaration_end = Some(child.end_byte());
                    prev_declaration_return_type = Some(identifier_text);
                }
            } else if child.kind() == "function_definition" {
                if let (Some(prev_end), Some(return_type)) = (prev_declaration_end, &prev_declaration_return_type) {
                    let func_start = child.start_byte();
                    if func_start >= prev_end && func_start < prev_end + 10 {
                        let mut func_cursor = child.walk();
                        let first_child_type = child.children(&mut func_cursor)
                            .find(|c| c.kind() == "type_identifier" || c.kind() == "primitive_type")
                            .and_then(|c| c.utf8_text(source_code.as_bytes()).ok());

                        if first_child_type.as_deref() == Some("JNICALL") {
                            jni_return_types.insert(child.start_byte(), return_type.clone());
                        }
                    }
                }
                prev_declaration_end = None;
                prev_declaration_return_type = None;
            }
        }

        jni_return_types
    }

    fn extract_c_functions(
        &self,
        node: Node,
        source_code: &str,
        file_id: FileId,
        graph: &Graph,
        functions: &mut Vec<CFunctionInfo>,
    ) {
        let jni_return_types = self.build_jni_return_type_map(node, source_code);

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "function_definition" {
                let jni_return = jni_return_types.get(&child.start_byte()).cloned();
                if let Some(func_info) = self.extract_c_function_info(child, source_code, file_id, jni_return) {
                    let _method_node_id = self.create_function_node(&func_info, graph);
                    functions.push(func_info);
                }
            }
        }
    }

    fn extract_cpp_functions(
        &self,
        node: Node,
        source_code: &str,
        file_id: FileId,
        graph: &Graph,
        functions: &mut Vec<CFunctionInfo>,
    ) {
        let jni_return_types = self.build_jni_return_type_map(node, source_code);

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "function_definition" {
                let jni_return = jni_return_types.get(&child.start_byte()).cloned();
                if let Some(func_info) = self.extract_c_function_info(child, source_code, file_id, jni_return) {
                    let _method_node_id = self.create_function_node(&func_info, graph);
                    functions.push(func_info);
                }
            }
        }
    }

    fn extract_c_function_info(
        &self,
        node: Node,
        source_code: &str,
        file_id: FileId,
        jni_return_type: Option<String>,
    ) -> Option<CFunctionInfo> {
        let mut name = String::new();
        let mut return_type = String::new();
        let mut parameters = Vec::new();
        let mut calls = Vec::new();

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "primitive_type" | "type_identifier" | "sized_type_specifier" | "enum_type_specifier" | "struct_type_specifier" | "union_type_specifier" | "void" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        return_type = text.to_string();
                    }
                }
                "function_declarator" => {
                    let info = self.extract_c_declarator(child, source_code);
                    name = info.0;
                    parameters = info.1;
                }
                "pointer_declarator" => {
                    let info = self.extract_c_pointer_declarator(child, source_code);
                    name = info.0;
                    parameters = info.1;
                }
                "compound_statement" | "statement" => {
                    calls = Self::extract_calls_from_node(child, source_code);
                }
                _ => {}
            }
        }

        if name.is_empty() {
            return None;
        }

        if return_type == "JNICALL" {
            if let Some(jni_ret) = jni_return_type {
                return_type = jni_ret;
            }
        }

        let signature = self.build_signature(&name, &parameters, &return_type);

        let location = FilePosition {
            file_id,
            range: TextRange {
                start: TextPosition::from_offset(node.start_byte()),
                end: TextPosition::from_offset(node.end_byte()),
            },
        };

        Some(CFunctionInfo {
            name,
            signature,
            return_type,
            parameters,
            is_static: false,
            location,
            calls,
        })
    }

    fn extract_calls_from_node(node: Node, source_code: &str) -> Vec<String> {
        let mut calls = Vec::new();
        Self::collect_call_expressions(node, source_code, &mut calls);
        calls
    }

    fn collect_call_expressions(node: Node, source_code: &str, calls: &mut Vec<String>) {
        if node.kind() == "call_expression" {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" || child.kind() == "field_identifier" {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        calls.push(text.to_string());
                    }
                } else if child.kind() == "qualified_identifier" {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        calls.push(text.to_string());
                    }
                } else if child.kind() == "field_expression" {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        calls.push(text.to_string());
                    }
                } else if child.kind() == "pointer_expression" {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        let cleaned = text.trim_start_matches("(*").trim_end_matches(")");
                        calls.push(cleaned.to_string());
                    }
                }
            }
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            Self::collect_call_expressions(child, source_code, calls);
        }
    }

    fn extract_c_declarator(
        &self,
        node: Node,
        source_code: &str,
    ) -> (String, Vec<CParameterInfo>) {
        let mut name = String::new();
        let mut parameters = Vec::new();

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "identifier" | "field_identifier" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        name = text.to_string();
                    }
                }
                "qualified_identifier" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        name = text.to_string();
                    }
                }
                "parameter_list" => {
                    parameters = self.extract_c_parameters(child, source_code);
                }
                _ => {}
            }
        }

        (name, parameters)
    }

    fn extract_c_pointer_declarator(
        &self,
        node: Node,
        source_code: &str,
    ) -> (String, Vec<CParameterInfo>) {
        let mut name = String::new();
        let mut parameters = Vec::new();

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "function_declarator" => {
                    let info = self.extract_c_declarator(child, source_code);
                    name = info.0;
                    parameters = info.1;
                }
                "identifier" | "field_identifier" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        name = text.to_string();
                    }
                }
                _ => {}
            }
        }

        (name, parameters)
    }

    fn extract_c_parameters(
        &self,
        node: Node,
        source_code: &str,
    ) -> Vec<CParameterInfo> {
        let mut parameters = Vec::new();
        let mut cursor = node.walk();

        for child in node.children(&mut cursor) {
            if child.kind() == "parameter_declaration" {
                let mut param_name = String::new();
                let mut param_type = String::new();

                let mut param_cursor = child.walk();
                for param_child in child.children(&mut param_cursor) {
                    match param_child.kind() {
                        "primitive_type" | "type_identifier" | "sized_type_specifier" | "enum_type_specifier" | "struct_type_specifier" | "union_type_specifier" | "void" => {
                            if let Ok(text) = param_child.utf8_text(source_code.as_bytes()) {
                                param_type = text.to_string();
                            }
                        }
                        "identifier" | "field_identifier" => {
                            if let Ok(text) = param_child.utf8_text(source_code.as_bytes()) {
                                param_name = text.to_string();
                            }
                        }
                        "pointer_declarator" => {
                            let mut pd_cursor = param_child.walk();
                            for pd_child in param_child.children(&mut pd_cursor) {
                                match pd_child.kind() {
                                    "identifier" | "field_identifier" => {
                                        if let Ok(text) = pd_child.utf8_text(source_code.as_bytes()) {
                                            param_name = text.to_string();
                                        }
                                    }
                                    "primitive_type" | "type_identifier" => {
                                        if let Ok(text) = pd_child.utf8_text(source_code.as_bytes()) {
                                            param_type = format!("{}*", text);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        "array_declarator" => {
                            if let Ok(text) = param_child.utf8_text(source_code.as_bytes()) {
                                param_name = text.to_string();
                            }
                        }
                        _ => {}
                    }
                }

                if !param_name.is_empty() || !param_type.is_empty() {
                    parameters.push(CParameterInfo {
                        name: if param_name.is_empty() { "anonymous".to_string() } else { param_name },
                        param_type,
                    });
                }
            }
        }

        parameters
    }

    fn build_signature(
        &self,
        name: &str,
        parameters: &[CParameterInfo],
        return_type: &str,
    ) -> String {
        let param_types: Vec<String> = parameters
            .iter()
            .map(|p| p.param_type.clone())
            .collect();

        format!("{}({}):{}", name, param_types.join(","), return_type)
    }

    fn create_function_node(&self, func_info: &CFunctionInfo, graph: &Graph) -> NodeId {
        let node_id = graph.create_node_with_location(
            "function",
            &func_info.signature,
            func_info.location.clone(),
        );

        let provenance = Provenance::new("treesitter-cpp", "0.23", "source");

        if !func_info.return_type.is_empty() {
            let return_node = graph.create_node(
                "return_type",
                &func_info.return_type,
            );
            graph.create_edge(
                node_id,
                return_node,
                Relation::returns_to(),
                Confidence::Accurate,
                provenance,
            );
        }

        node_id
    }
}

impl Default for CppSourceAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

pub struct CppSourceAnalysisTask {
    analyzer: CppSourceAnalyzer,
    source_files: Vec<(PathBuf, FileId, bool)>,
    source_contents: HashMap<FileId, String>,
}

impl CppSourceAnalysisTask {
    pub fn new() -> Self {
        Self {
            analyzer: CppSourceAnalyzer::new(),
            source_files: Vec::new(),
            source_contents: HashMap::new(),
        }
    }

    pub fn add_source_file(&mut self, path: PathBuf, file_id: FileId, content: String, is_cpp: bool) {
        self.source_contents.insert(file_id, content);
        self.source_files.push((path, file_id, is_cpp));
    }
}

impl Default for CppSourceAnalysisTask {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_c() {
        let source = r#"
#include <stdio.h>

int add(int a, int b) {
    return a + b;
}

void print_hello() {
    printf("Hello\n");
}
"#;

        let mut analyzer = CppSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);

        let functions = analyzer.parse_c_file(source, file_id, &graph).unwrap();

        assert_eq!(functions.len(), 2);

        let add_func = functions.iter().find(|f| f.name == "add").unwrap();
        assert_eq!(add_func.return_type, "int");
        assert_eq!(add_func.parameters.len(), 2);
        assert_eq!(add_func.parameters[0].name, "a");
        assert_eq!(add_func.parameters[0].param_type, "int");
        assert_eq!(add_func.parameters[1].name, "b");
        assert_eq!(add_func.parameters[1].param_type, "int");

        let hello_func = functions.iter().find(|f| f.name == "print_hello").unwrap();
        assert_eq!(hello_func.return_type, "void");
        assert_eq!(hello_func.parameters.len(), 0);
    }

    #[test]
    fn test_parse_jni_c() {
        let source = r#"
JNIEXPORT jint JNICALL Java_com_example_NativeLib_nativeAdd(JNIEnv *env, jobject obj, jint a, jint b) {
    return a + b;
}
"#;

        let mut analyzer = CppSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);

        let functions = analyzer.parse_c_file(source, file_id, &graph).unwrap();
        assert_eq!(functions.len(), 1);

        let jni_func = functions.iter().find(|f| f.name.contains("Java_com_example")).unwrap();
        assert_eq!(jni_func.return_type, "jint");
        assert_eq!(jni_func.parameters.len(), 4);
    }

    #[test]
    fn test_parse_simple_cpp() {
        let source = r#"
#include <jni.h>

class NativeLib {
public:
    static jint nativeAdd(JNIEnv *env, jobject obj, jint a, jint b);
};

jint NativeLib::nativeAdd(JNIEnv *env, jobject obj, jint a, jint b) {
    return a + b;
}
"#;

        let mut analyzer = CppSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);

        let functions = analyzer.parse_cpp_file(source, file_id, &graph).unwrap();
        assert!(functions.len() >= 1);
    }

    #[test]
    fn test_c_to_fragments() {
        let source = r#"
int multiply(int x, int y) {
    return x * y;
}

void process(int *data, int len) {
}
"#;

        let mut analyzer = CppSourceAnalyzer::new();
        let (nodes, edges) = analyzer.parse_c_to_fragments(source, "test-trace").unwrap();

        assert!(nodes.len() >= 2);
        assert!(edges.len() >= 2);

        let func_nodes: Vec<_> = nodes.iter().filter(|n| n.node_type == "function").collect();
        assert_eq!(func_nodes.len(), 2);

        let param_nodes: Vec<_> = nodes.iter().filter(|n| n.node_type == "parameter").collect();
        assert_eq!(param_nodes.len(), 4);
    }
}
