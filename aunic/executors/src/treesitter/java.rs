use tree_sitter::{Parser, Node};
use aunic::graph::{Graph, NodeId, NodeType, Relation, Confidence, Provenance};
use aunic::location::{FileId, FilePosition, TextRange, TextPosition};
use aunic::analysis_task::{AnalysisTask, AnalysisResult, NodeIndex, DefaultNodeMatcher, NodeMatcher};
use aunic::orchestrator::{FragmentNode, FragmentEdge, NodeSpec, EdgeSpec};
use std::path::PathBuf;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct JavaMethodInfo {
    pub name: String,
    pub signature: String,
    pub return_type: String,
    pub parameters: Vec<JavaParameterInfo>,
    pub modifiers: Vec<String>,
    pub location: FilePosition,
    pub calls: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct JavaParameterInfo {
    pub name: String,
    pub param_type: String,
}

#[derive(Debug, Clone)]
pub struct JavaClassInfo {
    pub name: String,
    pub package: String,
    pub methods: Vec<JavaMethodInfo>,
    pub fields: Vec<JavaFieldInfo>,
    pub location: FilePosition,
}

#[derive(Debug, Clone)]
pub struct JavaFieldInfo {
    pub name: String,
    pub field_type: String,
    pub modifiers: Vec<String>,
    pub location: FilePosition,
}

pub struct JavaSourceAnalyzer {
    parser: Parser,
}

impl JavaSourceAnalyzer {
    pub fn new() -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_java_orchard::LANGUAGE.into())
            .expect("Error loading Java grammar");
        
        Self { parser }
    }

    pub fn parse_java_file(
        &mut self,
        source_code: &str,
        file_id: FileId,
        graph: &Graph,
    ) -> Result<Vec<JavaMethodInfo>, String> {
        let tree = self
            .parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse Java source code".to_string())?;

        let root_node = tree.root_node();
        if root_node.has_error() {
            return Err("Java source code contains syntax errors".to_string());
        }

        let mut methods = Vec::new();
        self.extract_methods(root_node, source_code, file_id, graph, &mut methods);

        Ok(methods)
    }

    fn extract_methods(
        &self,
        node: Node,
        source_code: &str,
        file_id: FileId,
        graph: &Graph,
        methods: &mut Vec<JavaMethodInfo>,
    ) {
        match node.kind() {
            "method_declaration" => {
                if let Some(method_info) = self.extract_method_info(node, source_code, file_id) {
                    let method_node_id = self.create_method_node(&method_info, graph);
                    
                    for (idx, param) in method_info.parameters.iter().enumerate() {
                        let param_node_id = graph.create_node(
                            "parameter",
                            format!("{}.{}#{}: {}", 
                                method_info.signature,
                                param.name,
                                idx,
                                param.param_type
                            ),
                        );
                        
                        let provenance = Provenance::new("treesitter-java", "0.3", "source");
                        graph.create_edge(
                            method_node_id,
                            param_node_id,
                            Relation::parameter_to(),
                            Confidence::Accurate,
                            provenance,
                        );
                    }
                    
                    methods.push(method_info);
                }
            }
            _ => {
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    self.extract_methods(child, source_code, file_id, graph, methods);
                }
            }
        }
    }

    fn extract_method_info(
        &self,
        node: Node,
        source_code: &str,
        file_id: FileId,
    ) -> Option<JavaMethodInfo> {
        let mut name = String::new();
        let mut return_type = String::new();
        let mut parameters = Vec::new();
        let mut modifiers = Vec::new();
        let mut calls = Vec::new();

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "modifiers" => {
                    let mut mod_cursor = child.walk();
                    for mod_child in child.children(&mut mod_cursor) {
                        match mod_child.kind() {
                            "modifier" | "visibility" => {
                                if let Ok(text) = mod_child.utf8_text(source_code.as_bytes()) {
                                    modifiers.push(text.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "type" | "void_type" | "integral_type" | "floating_point_type" | "boolean_type" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        return_type = text.to_string();
                    }
                }
                "identifier" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        name = text.to_string();
                    }
                }
                "formal_parameters" => {
                    parameters = self.extract_parameters(child, source_code);
                }
                "block" | "constructor_body" => {
                    calls = Self::extract_method_calls(child, source_code);
                }
                _ => {}
            }
        }

        if name.is_empty() {
            return None;
        }

        let signature = self.build_method_signature(&name, &parameters, &return_type);
        
        let location = FilePosition {
            file_id,
            range: TextRange {
                start: TextPosition::from_offset(node.start_byte()),
                end: TextPosition::from_offset(node.end_byte()),
            },
        };

        Some(JavaMethodInfo {
            name,
            signature,
            return_type,
            parameters,
            modifiers,
            location,
            calls,
        })
    }

    fn extract_parameters(&self, node: Node, source_code: &str) -> Vec<JavaParameterInfo> {
        let mut parameters = Vec::new();
        let mut cursor = node.walk();

        for child in node.children(&mut cursor) {
            if child.kind() == "formal_parameter" {
                let mut param_name = String::new();
                let mut param_type = String::new();

                let mut param_cursor = child.walk();
                for param_child in child.children(&mut param_cursor) {
                    match param_child.kind() {
                        "type" | "type_identifier" | "integral_type" | "floating_point_type" | "boolean_type" | "scoped_type_identifier" | "generic_type" => {
                            if let Ok(text) = param_child.utf8_text(source_code.as_bytes()) {
                                param_type = text.to_string();
                            }
                        }
                        "array_type" => {
                            param_type = self.extract_array_type(param_child, source_code);
                        }
                        "identifier" => {
                            if let Ok(text) = param_child.utf8_text(source_code.as_bytes()) {
                                param_name = text.to_string();
                            }
                        }
                        _ => {}
                    }
                }

                if !param_name.is_empty() {
                    parameters.push(JavaParameterInfo {
                        name: param_name,
                        param_type,
                    });
                }
            }
        }

        parameters
    }

    fn extract_array_type(&self, node: Node, source_code: &str) -> String {
        let mut base_type = String::new();
        let mut dimensions = 0;
        
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "type_identifier" | "integral_type" | "floating_point_type" | "boolean_type" | "scoped_type_identifier" => {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        base_type = text.to_string();
                    }
                }
                "dimensions" => {
                    let mut dim_cursor = child.walk();
                    for dim_child in child.children(&mut dim_cursor) {
                        if dim_child.kind() == "[" {
                            dimensions += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        
        if base_type.is_empty() {
            String::new()
        } else {
            format!("{}{}", base_type, "[]".repeat(dimensions))
        }
    }

    fn build_method_signature(
        &self,
        name: &str,
        parameters: &[JavaParameterInfo],
        return_type: &str,
    ) -> String {
        let param_types: Vec<String> = parameters
            .iter()
            .map(|p| p.param_type.clone())
            .collect();
        
        format!("{}({}):{}", name, param_types.join(","), return_type)
    }

    fn create_method_node(&self, method_info: &JavaMethodInfo, graph: &Graph) -> NodeId {
        let node_id = graph.create_node_with_location(
            "method",
            &method_info.signature,
            method_info.location.clone(),
        );

        let provenance = Provenance::new("treesitter-java", "0.3", "source");
        
        if !method_info.return_type.is_empty() {
            let return_node = graph.create_node(
                "return_type",
                &method_info.return_type,
            );
            graph.create_edge(
                node_id,
                return_node,
                Relation::returns_to(),
                Confidence::Accurate,
                provenance.clone(),
            );
        }

        node_id
    }

    fn extract_method_calls(node: Node, source_code: &str) -> Vec<String> {
        let mut calls = Vec::new();
        Self::collect_method_invocations(node, source_code, &mut calls);
        calls
    }

    fn collect_method_invocations(node: Node, source_code: &str, calls: &mut Vec<String>) {
        if node.kind() == "method_invocation" {
            let mut cursor = node.walk();
            let children: Vec<Node> = node.children(&mut cursor).collect();
            let mut found_method_name = false;
            for child in children.iter().rev() {
                if child.kind() == "identifier" {
                    if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                        calls.push(text.to_string());
                        found_method_name = true;
                    }
                    break;
                }
            }
            if !found_method_name {
                for child in &children {
                    if child.kind() == "field_access" {
                        if let Ok(text) = child.utf8_text(source_code.as_bytes()) {
                            let parts: Vec<&str> = text.rsplit('.').collect();
                            if let Some(method_name) = parts.first() {
                                calls.push(method_name.to_string());
                            }
                        }
                        break;
                    }
                }
            }
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            Self::collect_method_invocations(child, source_code, calls);
        }
    }

    pub fn parse_java_to_fragments(
        &mut self,
        source_code: &str,
        trace_id: &str,
    ) -> Result<(Vec<FragmentNode>, Vec<FragmentEdge>), String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "parse_java_to_fragments({}B)", source_code.len()
        ));
        let tree = self.parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse Java source code".to_string())?;

        let root_node = tree.root_node();
        let mut methods = Vec::new();
        let file_id = FileId(0);
        let graph = Graph::new();
        self.extract_methods(root_node, source_code, file_id, &graph, &mut methods);

        Ok(Self::methods_to_fragments(&methods, trace_id, "treesitter-java"))
    }

    /// Parse Java source to NodeSpec/EdgeSpec for direct merge_batch.
    /// Internal tools should prefer this over parse_java_to_fragments.
    pub fn parse_java_to_specs(
        &mut self,
        source_code: &str,
        trace_id: &str,
    ) -> Result<(Vec<NodeSpec>, Vec<EdgeSpec>), String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "parse_java_to_specs({}B)", source_code.len()
        ));
        let tree = self.parser
            .parse(source_code, None)
            .ok_or_else(|| "Failed to parse Java source code".to_string())?;

        let root_node = tree.root_node();
        let mut methods = Vec::new();
        let file_id = FileId(0);
        let graph = Graph::new();
        self.extract_methods(root_node, source_code, file_id, &graph, &mut methods);

        Ok(Self::methods_to_specs(&methods, trace_id, "treesitter-java"))
    }

    fn methods_to_fragments(
        methods: &[JavaMethodInfo],
        trace_id: &str,
        tool: &str,
    ) -> (Vec<FragmentNode>, Vec<FragmentEdge>) {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();

        let mut next_id: i64 = 0;

        for method in methods {
            let method_id = next_id;
            next_id += 1;
            let mut node_attrs = HashMap::new();
            node_attrs.insert("tool".to_string(), tool.to_string());
            node_attrs.insert("return_type".to_string(), method.return_type.clone());
            let short_name = method.signature.rsplit('.').next().unwrap_or(&method.signature).to_string();
            node_attrs.insert("short_name".to_string(), short_name);

            nodes.push(FragmentNode {
                id: method_id,
                node_type: "method".to_string(),
                attributes: node_attrs,
            });

            for (_idx, _param) in method.parameters.iter().enumerate() {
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
                    from: method_id,
                    to: param_id,
                    relation: "parameter_to".to_string(),
                    confidence: "accurate".to_string(),
                    attributes: edge_attrs,
                });
            }

            for _called_name in &method.calls {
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
                    from: method_id,
                    to: called_id,
                    relation: "calls".to_string(),
                    confidence: "may".to_string(),
                    attributes: call_attrs,
                });
            }
        }

        (nodes, edges)
    }

    fn methods_to_specs(
        methods: &[JavaMethodInfo],
        trace_id: &str,
        tool: &str,
    ) -> (Vec<NodeSpec>, Vec<EdgeSpec>) {
        let mut node_specs = Vec::new();
        let mut edge_specs = Vec::new();
        let provenance = aunic::graph::Provenance::new(tool, "", trace_id);

        for method in methods {
            let mut node_attrs = HashMap::new();
            node_attrs.insert("tool".to_string(), tool.to_string());
            node_attrs.insert("return_type".to_string(), method.return_type.clone());
            let short_name = method.signature.rsplit('.').next().unwrap_or(&method.signature).to_string();
            node_attrs.insert("short_name".to_string(), short_name);

            node_specs.push(NodeSpec {
                name: method.signature.clone(),
                node_type: aunic::graph::NodeType::new("method"),
                attributes: node_attrs,
                source_location: None,
            });

            for (idx, param) in method.parameters.iter().enumerate() {
                let param_id = format!("{}#{}:{}", method.signature, idx, param.param_type);
                let mut param_attrs = HashMap::new();
                param_attrs.insert("tool".to_string(), tool.to_string());

                node_specs.push(NodeSpec {
                    name: param_id.clone(),
                    node_type: aunic::graph::NodeType::new("parameter"),
                    attributes: param_attrs,
                    source_location: None,
                });

                edge_specs.push(EdgeSpec {
                    from_name: method.signature.clone(),
                    to_name: param_id,
                    relation: aunic::graph::Relation::parameter_to(),
                    confidence: aunic::graph::Confidence::Accurate,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });
            }

            for called_name in &method.calls {
                edge_specs.push(EdgeSpec {
                    from_name: method.signature.clone(),
                    to_name: called_name.clone(),
                    relation: aunic::graph::Relation::calls(),
                    confidence: aunic::graph::Confidence::May,
                    provenance: provenance.clone(),
                    attributes: HashMap::new(),
                });
            }
        }

        (node_specs, edge_specs)
    }
}

impl Default for JavaSourceAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

pub struct JavaSourceAnalysisTask {
    analyzer: JavaSourceAnalyzer,
    source_files: Vec<(PathBuf, FileId)>,
    source_contents: HashMap<FileId, String>,
}

impl JavaSourceAnalysisTask {
    pub fn new() -> Self {
        Self {
            analyzer: JavaSourceAnalyzer::new(),
            source_files: Vec::new(),
            source_contents: HashMap::new(),
        }
    }
    
    pub fn add_source_file(&mut self, path: PathBuf, file_id: FileId, content: String) {
        self.source_contents.insert(file_id, content);
        self.source_files.push((path, file_id));
    }
}

impl AnalysisTask for JavaSourceAnalysisTask {
    fn name(&self) -> &str {
        "treesitter-java"
    }
    
    fn description(&self) -> &str {
        "Parse Java source files using tree-sitter and build method call graph"
    }
    
    fn execute(
        &mut self,
        graph: &Graph,
        node_index: &mut NodeIndex,
    ) -> Result<AnalysisResult, String> {
        let mut nodes_added = 0;
        let mut nodes_updated = 0;
        let mut edges_added = 0;
        let edges_updated = 0;
        
        let method_matcher = DefaultNodeMatcher {
            node_type: NodeType::new("method"),
        };
        
        for (path, file_id) in &self.source_files {
            let content = self.source_contents.get(file_id)
                .ok_or_else(|| format!("Source content not found for file: {:?}", path))?;
            
            let methods = self.analyzer.parse_java_file(content, *file_id, graph)?;
            
            for method in &methods {
                let match_result = method_matcher.match_node(
                    &NodeType::new("method"),
                    &method.signature,
                    graph,
                    node_index,
                );
                
                let method_node_id = match match_result.matched_node_id {
                    Some(existing_id) => {
                        nodes_updated += 1;
                        existing_id
                    }
                    None => {
                        let new_id = graph.create_node_with_location(
                            "method",
                            &method.signature,
                            method.location.clone(),
                        );
                        let short_name = method.signature.rsplit('.').next().unwrap_or(&method.signature);
                        graph.set_node_attribute(new_id, "short_name", short_name);
                        nodes_added += 1;
                        new_id
                    }
                };
                
                let provenance = Provenance::new("treesitter-java", "0.3", "source");
                
                if !method.return_type.is_empty() {
                    let return_matcher = DefaultNodeMatcher {
                        node_type: NodeType::new("return_type"),
                    };
                    
                    let return_node_id = return_matcher.match_or_create(
                        NodeType::new("return_type"),
                        method.return_type.clone(),
                        graph,
                        node_index,
                    );
                    
                    graph.create_edge(
                        method_node_id,
                        return_node_id,
                        Relation::returns_to(),
                        Confidence::Accurate,
                        provenance.clone(),
                    );
                    edges_added += 1;
                }
                
                for (idx, param) in method.parameters.iter().enumerate() {
                    let param_name = format!("{}.{}#{}: {}", 
                        method.signature,
                        param.name,
                        idx,
                        param.param_type
                    );
                    
                    let param_matcher = DefaultNodeMatcher {
                        node_type: NodeType::new("parameter"),
                    };
                    
                    let param_node_id = param_matcher.match_or_create(
                        NodeType::new("parameter"),
                        param_name.clone(),
                        graph,
                        node_index,
                    );
                    
                    graph.create_edge(
                        method_node_id,
                        param_node_id,
                        Relation::parameter_to(),
                        Confidence::Accurate,
                        provenance.clone(),
                    );
                    edges_added += 1;
                }

                for called_name in &method.calls {
                    let call_matcher = DefaultNodeMatcher {
                        node_type: NodeType::new("method"),
                    };

                    let called_node_id = call_matcher.match_or_create(
                        NodeType::new("method"),
                        called_name.clone(),
                        graph,
                        node_index,
                    );

                    graph.create_edge(
                        method_node_id,
                        called_node_id,
                        Relation::calls(),
                        Confidence::May,
                        provenance.clone(),
                    );
                    edges_added += 1;
                }
            }
        }
        
        Ok(AnalysisResult {
            nodes_added,
            nodes_updated,
            edges_added,
            edges_updated,
            metadata: HashMap::new(),
        })
    }
    
    fn node_matcher(&self) -> Box<dyn NodeMatcher> {
        Box::new(DefaultNodeMatcher {
            node_type: NodeType::new("method"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aunic::graph::NodeType;

    #[test]
    fn test_debug_ast_structure() {
        let source = r#"
public class Test {
    public void foo(String s) {
    }
}
"#;

        let mut analyzer = JavaSourceAnalyzer::new();
        let tree = analyzer.parser.parse(source, None).unwrap();
        
        fn print_tree(node: tree_sitter::Node, source: &str, indent: usize) {
            let indent_str = "  ".repeat(indent);
            let text = if node.child_count() == 0 {
                if let Ok(t) = node.utf8_text(source.as_bytes()) {
                    format!(" = \"{}\"", t)
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            println!("{}{}{}", indent_str, node.kind(), text);
            
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                print_tree(child, source, indent + 1);
            }
        }
        
        print_tree(tree.root_node(), source, 0);
    }

    #[test]
    fn test_debug_array_type() {
        let source = r#"
public class Test {
    public void main(String[] args) {
    }
}
"#;

        let mut analyzer = JavaSourceAnalyzer::new();
        let tree = analyzer.parser.parse(source, None).unwrap();
        
        fn print_tree(node: tree_sitter::Node, source: &str, indent: usize) {
            let indent_str = "  ".repeat(indent);
            let text = if node.child_count() == 0 {
                if let Ok(t) = node.utf8_text(source.as_bytes()) {
                    format!(" = \"{}\"", t)
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            println!("{}{}{}", indent_str, node.kind(), text);
            
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                print_tree(child, source, indent + 1);
            }
        }
        
        print_tree(tree.root_node(), source, 0);
    }

    #[test]
    fn test_parse_simple_java_class() {
        let source = r#"
public class HelloWorld {
    public static void main(String[] args) {
        System.out.println("Hello");
    }
    
    public int add(int a, int b) {
        return a + b;
    }
}
"#;

        let mut analyzer = JavaSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);
        
        let methods = analyzer.parse_java_file(source, file_id, &graph);
        
        assert!(methods.is_ok());
        let methods = methods.unwrap();
        assert_eq!(methods.len(), 2);
        
        let main_method = methods.iter().find(|m| m.name == "main").unwrap();
        assert_eq!(main_method.return_type, "void");
        assert_eq!(main_method.parameters.len(), 1);
        assert_eq!(main_method.parameters[0].name, "args");
        assert_eq!(main_method.parameters[0].param_type, "String[]");
        
        let add_method = methods.iter().find(|m| m.name == "add").unwrap();
        assert_eq!(add_method.return_type, "int");
        assert_eq!(add_method.parameters.len(), 2);
        assert_eq!(add_method.parameters[0].name, "a");
        assert_eq!(add_method.parameters[1].name, "b");
    }

    #[test]
    fn test_method_signature() {
        let source = r#"
public class Calculator {
    public double calculate(double x, double y, String op) {
        return 0.0;
    }
}
"#;

        let mut analyzer = JavaSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);
        
        let methods = analyzer.parse_java_file(source, file_id, &graph).unwrap();
        assert_eq!(methods.len(), 1);
        
        let method = &methods[0];
        assert_eq!(method.name, "calculate");
        assert_eq!(method.signature, "calculate(double,double,String):double");
        assert_eq!(method.return_type, "double");
        assert_eq!(method.parameters.len(), 3);
    }

    #[test]
    fn test_graph_nodes_and_edges() {
        let source = r#"
public class Test {
    public void foo(String s) {
    }
}
"#;

        let mut analyzer = JavaSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);
        
        let methods = analyzer.parse_java_file(source, file_id, &graph).unwrap();
        assert_eq!(methods.len(), 1);
        
        let method_type = NodeType::new("method");
        let method_nodes = graph.find_nodes_by_type(&method_type);
        assert_eq!(method_nodes.len(), 1);
        assert_eq!(method_nodes[0].name, "foo(String):void");
        
        let param_type = NodeType::new("parameter");
        let param_nodes = graph.find_nodes_by_type(&param_type);
        assert_eq!(param_nodes.len(), 1);
        
        let return_type = NodeType::new("return_type");
        let return_nodes = graph.find_nodes_by_type(&return_type);
        assert_eq!(return_nodes.len(), 1);
        assert_eq!(return_nodes[0].name, "void");
    }

    #[test]
    fn test_method_modifiers() {
        let source = r#"
public class Modifiers {
    private static final int MAX_SIZE = 100;
    
    public synchronized void doSomething() {
    }
    
    protected abstract void doNothing();
}
"#;

        let mut analyzer = JavaSourceAnalyzer::new();
        let graph = Graph::new();
        let file_id = FileId(1);
        
        let methods = analyzer.parse_java_file(source, file_id, &graph).unwrap();
        assert_eq!(methods.len(), 2);
        
        let do_something = methods.iter().find(|m| m.name == "doSomething").unwrap();
        assert!(do_something.modifiers.contains(&"public".to_string()));
        assert!(do_something.modifiers.contains(&"synchronized".to_string()));
        
        let do_nothing = methods.iter().find(|m| m.name == "doNothing").unwrap();
        assert!(do_nothing.modifiers.contains(&"protected".to_string()));
        assert!(do_nothing.modifiers.contains(&"abstract".to_string()));
    }
}
