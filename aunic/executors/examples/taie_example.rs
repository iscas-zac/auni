use aunic::{LspServer, NotificationSender, Graph, NodeType, Relation, Confidence, Provenance, FileId, AnalysisTask, ToolDescriptor, ToolType};
use aunic_executors::JavaSourceAnalysisTask;
use log::{Level, Metadata, Record};
use std::sync::{Arc, Mutex, OnceLock};
use serde_json::Value;
use std::process::Command;
use std::fs;
use std::path::{Path, PathBuf};
use std::collections::HashMap;

static LSP_LOGGER: OnceLock<LspLogger> = OnceLock::new();

struct LspLogger {
    sender: Mutex<Option<aunic::NotificationSender>>,
}

impl LspLogger {
    fn new() -> Self {
        Self {
            sender: Mutex::new(None),
        }
    }

    fn set_sender(&self, sender: aunic::NotificationSender) {
        *self.sender.lock().unwrap() = Some(sender);
    }
}

impl log::Log for LspLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.target().starts_with("aunic::")
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let message = format!("[{}] {}", record.target(), record.args());
            if let Ok(sender_mutex) = self.sender.lock() {
                if let Some(sender) = sender_mutex.as_ref() {
                    let typ = match record.level() {
                        Level::Error => lsp_types::MessageType::ERROR,
                        Level::Warn => lsp_types::MessageType::WARNING,
                        Level::Info => lsp_types::MessageType::INFO,
                        Level::Debug | Level::Trace => lsp_types::MessageType::LOG,
                    };
                    let _ = sender.log_message(&message, typ);
                }
            }
        }
    }

    fn flush(&self) {}
}

fn init_lsp_logger() {
    let logger = LspLogger::new();
    log::set_max_level(log::LevelFilter::Debug);
    let _ = log::set_logger(LSP_LOGGER.get_or_init(|| logger));
}

fn set_logger_sender(sender: NotificationSender) {
    if let Some(logger) = LSP_LOGGER.get() {
        logger.set_sender(sender);
    }
}

fn main() {
    init_lsp_logger();

    let taie_jar_path = Arc::new(Mutex::new(String::new()));
    let taie_home = std::env::var("TAIE_HOME")
        .unwrap_or_else(|_| "/home/zhangchi/auni/auni_pixi/Tai-e".to_string());
    
    let java_source_root = Arc::new(Mutex::new(Option::<PathBuf>::None));
    let java_package_prefix = Arc::new(Mutex::new(String::from("com.github.tjake.jlama.")));
    
    let call_graph = Arc::new(Mutex::new(Graph::new()));
    let node_name_to_id = Arc::new(Mutex::new(std::collections::HashMap::new()));

    LspServer::new()
        .register_tool(ToolDescriptor::new("taie", "0.5.4", ToolType::Inline))
        .register_builtin_treesitter()
        .on_start(|sender| {
            set_logger_sender(sender);
            log::info!(target: "aunic::taie", "TAIE LSP server started");
        })
        .on_action_with_desc("analyzeJar", "Analyze JAR file with Tai-e", {
            let taie_jar_path = taie_jar_path.clone();
            let taie_home = taie_home.clone();
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let mut jar_path_lock = taie_jar_path.lock().unwrap();
                if jar_path_lock.is_empty() {
                    let workspace_root = std::env::current_dir()
                        .unwrap_or_else(|_| Path::new("/home/zhangchi/auni/auni_pixi").to_path_buf());
                    
                    let possible_jars = vec![
                        workspace_root.join("analyzed_projects").join("Jlama").join("jlama-core").join("target").join("jlama-core-0.9.0-beta.jar"),
                        Path::new("/home/zhangchi/auni/auni_pixi/analyzed_projects/Jlama/jlama-core/target/jlama-core-0.9.0-beta.jar").to_path_buf(),
                    ];
                    
                    for jar_path in possible_jars {
                        if jar_path.exists() {
                            let jar_str = jar_path.to_string_lossy().to_string();
                            *jar_path_lock = jar_str.clone();
                            log::info!(target: "aunic::taie", "Auto-set TAIE jar path: {}", jar_str);
                            break;
                        }
                    }
                    
                    if jar_path_lock.is_empty() {
                        return Some(serde_json::json!({
                            "success": false,
                            "message": "Could not find jlama-core-0.9.0-beta.jar"
                        }));
                    }
                }
                
                let jar_path = jar_path_lock.clone();
                drop(jar_path_lock);

                match list_methods_with_taie(&jar_path, &taie_home) {
                    Ok(methods) => {
                        log::info!(target: "aunic::taie", "Found {} methods from bytecode", methods.len());
                        
                        let mut graph = call_graph.lock().unwrap();
                        let mut name_to_id = node_name_to_id.lock().unwrap();
                        
                        let prov = Provenance::new("Tai-e", "0.5.4", "jar-analysis")
                            .with_environment("java")
                            .with_toolchain_version("java-25");
                        
                        let method_type = NodeType::new("method");
                        let mut new_count = 0;
                        let mut existing_count = 0;
                        for method in &methods {
                            if !name_to_id.contains_key(method) {
                                let id = graph.create_node(method_type.clone(), method.clone());
                                name_to_id.insert(method.clone(), id);
                                new_count += 1;
                            } else {
                                existing_count += 1;
                            }
                        }
                        
                        log::info!(target: "aunic::taie", "Bytecode analysis: {} new nodes, {} existing nodes merged, total {} nodes in graph", 
                            new_count, existing_count, graph.node_count());
                        
                        // Return ALL method nodes from the graph
                        let all_methods: Vec<serde_json::Value> = graph.find_nodes_by_type(&NodeType::new("method"))
                            .iter()
                            .map(|m| serde_json::json!({
                                "name": m.name,
                                "has_source": m.source_location.is_some(),
                            }))
                            .collect();
                        
                        log::info!(target: "aunic::taie", "Returning {} total method nodes from graph", all_methods.len());
                        
                        Some(serde_json::json!({
                            "success": true,
                            "functions": methods,
                            "all_methods": all_methods,
                        }))
                    }
                    Err(e) => {
                        log::error!(target: "aunic::taie", "Failed to list methods: {}", e);
                        Some(serde_json::json!({
                            "success": false,
                            "message": format!("Failed to list methods: {}", e)
                        }))
                    }
                }
            }
        })
        .on_action_with_desc("analyzeMethodCalls", "Analyze method call graph", {
            let taie_jar_path = taie_jar_path.clone();
            let taie_home = taie_home.clone();
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |params: Value, _ctx: &aunic::ActionContext| {
                if let Some(method_signature) = params.get("methodSignature").and_then(|p| p.as_str()) {
                    log::info!(target: "aunic::taie", "analyzeMethodCalls for: {}", method_signature);
                    let jar_path = taie_jar_path.lock().unwrap();
                    if jar_path.is_empty() {
                        return Some(serde_json::json!({
                            "success": false,
                            "message": "TAIE jar path not set. Please call setTaieJarPath first."
                        }));
                    }

                    match analyze_method_calls_with_taie(&jar_path, method_signature, &taie_home) {
                        Ok(callees) => {
                            let graph = call_graph.lock().unwrap();
                            let mut name_to_id = node_name_to_id.lock().unwrap();
                            
                            let prov = Provenance::new("Tai-e", "0.5.4", "method-call-analysis")
                                .with_environment("java")
                                .with_toolchain_version("java-25");
                            
                            let caller_id = if let Some(&id) = name_to_id.get(method_signature) {
                                id
                            } else {
                                let id = graph.create_node(NodeType::new("method"), method_signature.to_string());
                                name_to_id.insert(method_signature.to_string(), id);
                                id
                            };
                            
                            for callee in &callees {
                                let callee_id = if let Some(&id) = name_to_id.get(callee) {
                                    id
                                } else {
                                    let id = graph.create_node(NodeType::new("method"), callee.clone());
                                    name_to_id.insert(callee.clone(), id);
                                    id
                                };
                                
                                graph.create_edge(caller_id, callee_id, Relation::calls(), Confidence::Accurate, prov.clone());
                            }
                            
                            log::info!(target: "aunic::taie", "Analyzed {} callees for method: {}", callees.len(), method_signature);
                            
                            Some(serde_json::json!({
                                "success": true,
                                "methodSignature": method_signature,
                                "callees": callees
                            }))
                        }
                        Err(e) => {
                            log::error!(target: "aunic::taie", "Method call analysis failed: {}", e);
                            Some(serde_json::json!({
                                "success": false,
                                "message": format!("Method call analysis failed: {}", e)
                            }))
                        }
                    }
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Invalid method signature provided"
                    }))
                }
            }
        })
        .on_action_with_desc("getFunctionCalls", "Get function calls", {
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |params: Value, _ctx: &aunic::ActionContext| {
                if let Some(function_name) = params.get("functionName").and_then(|p| p.as_str()) {
                    let graph = call_graph.lock().unwrap();
                    let name_to_id = node_name_to_id.lock().unwrap();
                    
                    if let Some(&node_id) = name_to_id.get(function_name) {
                        let callers: Vec<String> = graph.predecessors(node_id)
                            .iter()
                            .filter_map(|id| graph.get_node(*id).map(|n| n.name))
                            .collect();
                        
                        let callees: Vec<String> = graph.successors(node_id)
                            .iter()
                            .filter_map(|id| graph.get_node(*id).map(|n| n.name))
                            .collect();
                        
                        Some(serde_json::json!({
                            "success": true,
                            "functionName": function_name,
                            "callers": callers,
                            "callees": callees
                        }))
                    } else {
                        Some(serde_json::json!({
                            "success": false,
                            "message": format!("Function not found: {}", function_name)
                        }))
                    }
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Invalid function name provided"
                    }))
                }
            }
        })
        .on_action_with_desc("setAndAnalyzeJavaSources", "Set source root and analyze", {
            let java_source_root = java_source_root.clone();
            let java_package_prefix = java_package_prefix.clone();
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let default_root = PathBuf::from("/home/zhangchi/auni/auni_pixi/analyzed_projects/Jlama/jlama-core/src/main/java");
                if !default_root.exists() || !default_root.is_dir() {
                    return Some(serde_json::json!({
                        "success": false,
                        "message": format!("Default Java source root not found: {:?}", default_root)
                    }));
                }
                
                *java_source_root.lock().unwrap() = Some(default_root.clone());
                log::info!(target: "aunic::taie", "Set Java source root: {:?}", default_root);
                
                log::info!(target: "aunic::taie", "Analyzing Java sources from: {:?}", default_root);
                
                match analyze_java_sources(&default_root, &java_package_prefix, &call_graph, &node_name_to_id) {
                    Ok(result) => {
                        log::info!(target: "aunic::taie", "Analysis complete: {:?}", result);
                        Some(serde_json::json!({
                            "success": true,
                            "message": format!("Analyzed {} Java files, found {} methods", 
                                result.get("files_analyzed").and_then(|v| v.as_u64()).unwrap_or(0),
                                result.get("methods_mapped").and_then(|v| v.as_u64()).unwrap_or(0)),
                            "result": result
                        }))
                    }
                    Err(e) => {
                        log::error!(target: "aunic::taie", "Source analysis failed: {}", e);
                        Some(serde_json::json!({
                            "success": false,
                            "message": format!("Source analysis failed: {}", e)
                        }))
                    }
                }
            }
        })
        .on_action_with_desc("setJavaSourceRoot", "Set Java source root directory", {
            let java_source_root = java_source_root.clone();
            move |params: Value, _ctx: &aunic::ActionContext| {
                if let Some(root_path) = params.get("sourceRoot").and_then(|p| p.as_str()) {
                    let path = PathBuf::from(root_path);
                    if path.exists() && path.is_dir() {
                        *java_source_root.lock().unwrap() = Some(path.clone());
                        log::info!(target: "aunic::taie", "Set Java source root: {:?}", path);
                        Some(serde_json::json!({
                            "success": true,
                            "message": format!("Set Java source root to: {}", root_path)
                        }))
                    } else {
                        Some(serde_json::json!({
                            "success": false,
                            "message": format!("Path does not exist or is not a directory: {}", root_path)
                        }))
                    }
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Invalid source root provided"
                    }))
                }
            }
        })
        .on_action_with_desc("setJavaSourceRootAuto", "Auto-detect Java source root", {
            let java_source_root = java_source_root.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let default_root = PathBuf::from("/home/zhangchi/auni/auni_pixi/analyzed_projects/Jlama/jlama-core/src/main/java");
                if default_root.exists() && default_root.is_dir() {
                    *java_source_root.lock().unwrap() = Some(default_root.clone());
                    log::info!(target: "aunic::taie", "Auto-set Java source root: {:?}", default_root);
                    Some(serde_json::json!({
                        "success": true,
                        "message": format!("Auto-set Java source root to: {:?}", default_root)
                    }))
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": format!("Default Java source root not found: {:?}", default_root)
                    }))
                }
            }
        })
        .on_action_with_desc("analyzeJavaSources", "Analyze Java source files", {
            let java_source_root = java_source_root.clone();
            let java_package_prefix = java_package_prefix.clone();
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let source_root = java_source_root.lock().unwrap();
                if let Some(ref root) = *source_root {
                    log::info!(target: "aunic::taie", "Analyzing Java sources from: {:?}", root);
                    
                    match analyze_java_sources(root, &java_package_prefix, &call_graph, &node_name_to_id) {
                        Ok(result) => {
                            log::info!(target: "aunic::taie", "Analysis complete: {:?}", result);
                            Some(serde_json::json!({
                                "success": true,
                                "result": result
                            }))
                        }
                        Err(e) => {
                            log::error!(target: "aunic::taie", "Source analysis failed: {}", e);
                            Some(serde_json::json!({
                                "success": false,
                                "message": format!("Source analysis failed: {}", e)
                            }))
                        }
                    }
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Java source root not set. Please call setJavaSourceRoot first."
                    }))
                }
            }
        })
        .on_action_with_desc("getAllMethods", "Get all analyzed methods", {
            let call_graph = call_graph.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let graph = call_graph.lock().unwrap();
                let method_type = NodeType::new("method");
                let methods = graph.find_nodes_by_type(&method_type);
                
                let method_list: Vec<serde_json::Value> = methods
                    .into_iter()
                    .map(|node| {
                        serde_json::json!({
                            "name": node.name,
                            "has_source": node.source_location.is_some(),
                            "file": node.source_location.as_ref().map(|loc| {
                                loc.file_id.0.to_string()
                            }),
                        })
                    })
                    .collect();
                
                Some(serde_json::json!({
                    "success": true,
                    "methods": method_list,
                    "total": method_list.len()
                }))
            }
        })
        .on_action_with_desc("getNodeInfo", "Get node information", {
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |params: Value, _ctx: &aunic::ActionContext| {
                if let Some(node_name) = params.get("nodeName").and_then(|p| p.as_str()) {
                    let graph = call_graph.lock().unwrap();
                    let name_to_id = node_name_to_id.lock().unwrap();
                    
                    if let Some(&node_id) = name_to_id.get(node_name) {
                        if let Some(node) = graph.get_node(node_id) {
                            let callers: Vec<String> = graph.predecessors(node_id)
                                .iter()
                                .filter_map(|id| graph.get_node(*id).map(|n| n.name))
                                .collect();
                            
                            let callees: Vec<String> = graph.successors(node_id)
                                .iter()
                                .filter_map(|id| graph.get_node(*id).map(|n| n.name))
                                .collect();
                            
                            Some(serde_json::json!({
                                "success": true,
                                "node": {
                                    "name": node.name,
                                    "node_type": node.node_type.0,
                                    "has_source_location": node.source_location.is_some(),
                                    "source_location": node.source_location.as_ref().map(|loc| {
                                        serde_json::json!({
                                            "file_id": loc.file_id.0,
                                            "start_offset": loc.range.start.offset,
                                            "end_offset": loc.range.end.offset,
                                        })
                                    }),
                                },
                                "callers": callers,
                                "callees": callees,
                                "caller_count": callers.len(),
                                "callee_count": callees.len(),
                            }))
                        } else {
                            Some(serde_json::json!({
                                "success": false,
                                "message": format!("Node not found: {}", node_name)
                            }))
                        }
                    } else {
                        Some(serde_json::json!({
                            "success": false,
                            "message": format!("Node not in index: {}", node_name)
                        }))
                    }
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Invalid node name provided"
                    }))
                }
            }
        })
        .on_action_with_desc("getNodeEdges", "Get node edges", {
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |params: Value, _ctx: &aunic::ActionContext| {
                if let Some(node_name) = params.get("nodeName").and_then(|p| p.as_str()) {
                    let graph = call_graph.lock().unwrap();
                    let name_to_id = node_name_to_id.lock().unwrap();
                    
                    if let Some(&node_id) = name_to_id.get(node_name) {
                        if let Some(_node) = graph.get_node(node_id) {
                            let incoming: Vec<serde_json::Value> = graph.incoming_edges(node_id)
                                .iter()
                                .filter_map(|edge| {
                                    graph.get_node(edge.from).map(|from_node| {
                                        serde_json::json!({
                                            "from": from_node.name,
                                            "to": node_name,
                                            "relation": edge.relation.as_str(),
                                            "confidence": edge.confidence.as_str(),
                                        })
                                    })
                                })
                                .collect();
                            
                            let outgoing: Vec<serde_json::Value> = graph.outgoing_edges(node_id)
                                .iter()
                                .filter_map(|edge| {
                                    graph.get_node(edge.to).map(|to_node| {
                                        serde_json::json!({
                                            "from": node_name,
                                            "to": to_node.name,
                                            "relation": edge.relation.as_str(),
                                            "confidence": edge.confidence.as_str(),
                                        })
                                    })
                                })
                                .collect();
                            
                            Some(serde_json::json!({
                                "success": true,
                                "node": node_name,
                                "incoming": incoming,
                                "outgoing": outgoing,
                                "incoming_count": incoming.len(),
                                "outgoing_count": outgoing.len(),
                            }))
                        } else {
                            Some(serde_json::json!({
                                "success": false,
                                "message": format!("Node not found: {}", node_name)
                            }))
                        }
                    } else {
                        Some(serde_json::json!({
                            "success": false,
                            "message": format!("Node not in index: {}", node_name)
                        }))
                    }
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Invalid node name provided"
                    }))
                }
            }
        })
        .on_action_with_desc("getSourceMethodMapping", "Get source-to-method mapping", {
            let call_graph = call_graph.clone();
            let node_name_to_id = node_name_to_id.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let graph = call_graph.lock().unwrap();
                let name_to_id = node_name_to_id.lock().unwrap();
                
                let method_type = NodeType::new("method");
                let methods = graph.find_nodes_by_type(&method_type);
                
                let mappings: Vec<serde_json::Value> = methods
                    .into_iter()
                    .filter(|node| node.source_location.is_some())
                    .map(|node| {
                        serde_json::json!({
                            "signature": node.name,
                            "source_location": node.source_location.as_ref().map(|loc| {
                                serde_json::json!({
                                    "file_id": loc.file_id.0,
                                    "start_offset": loc.range.start.offset,
                                    "end_offset": loc.range.end.offset,
                                })
                            })
                        })
                    })
                    .collect();
                
                Some(serde_json::json!({
                    "success": true,
                    "mappings": mappings,
                    "total_methods": mappings.len()
                }))
            }
        })
        .run();
}

fn list_methods_with_taie(jar_path: &str, taie_home: &str) -> Result<Vec<String>, String> {
    let taie_jar = Path::new(taie_home)
        .join("build")
        .join("tai-e-all-0.5.4-SNAPSHOT.jar");
    
    if !taie_jar.exists() {
        return Err(format!("Tai-e jar not found at: {:?}", taie_jar));
    }

    if !Path::new(jar_path).exists() {
        return Err(format!("JAR file not found: {}", jar_path));
    }

    let output_file = "/tmp/taie-methods.txt";
    let java_version = "25";

    log::info!(target: "aunic::taie", "Listing methods from: {} with Java {}", jar_path, java_version);

    let output = Command::new("pixi")
        .arg("run")
        .arg("java")
        .arg("-cp")
        .arg(&taie_jar)
        .arg("pascal.taie.analysis.pta.plugin.aunic.CallGraphBuilder")
        .arg(jar_path)
        .arg(output_file)
        .arg(java_version)
        .current_dir(taie_home)
        .output()
        .map_err(|e| format!("Failed to execute java: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    
    log::debug!(target: "aunic::taie", "Tai-e stdout: {}", stdout);
    if !output.status.success() {
        log::error!(target: "aunic::taie", "Tai-e stderr: {}", stderr);
        return Err(format!("Tai-e analysis failed: {}", stderr));
    }

    let content = fs::read_to_string(output_file)
        .map_err(|e| format!("Failed to read output file: {}", e))?;

    let methods: Vec<String> = content
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect();

    Ok(methods)
}

fn analyze_method_calls_with_taie(jar_path: &str, method_signature: &str, taie_home: &str) -> Result<Vec<String>, String> {
    let taie_jar = Path::new(taie_home)
        .join("build")
        .join("tai-e-all-0.5.4-SNAPSHOT.jar");
    
    if !taie_jar.exists() {
        return Err(format!("Tai-e jar not found at: {:?}", taie_jar));
    }

    if !Path::new(jar_path).exists() {
        return Err(format!("JAR file not found: {}", jar_path));
    }

    let output_file = "/tmp/taie-method-calls.txt";
    let java_version = "25";

    log::info!(target: "aunic::taie", "Analyzing method calls for: {} with Java {}", method_signature, java_version);

    let output = Command::new("pixi")
        .arg("run")
        .arg("java")
        .arg("-cp")
        .arg(&taie_jar)
        .arg("pascal.taie.analysis.pta.plugin.aunic.MethodCallAnalyzer")
        .arg(jar_path)
        .arg(method_signature)
        .arg(output_file)
        .arg(java_version)
        .current_dir(taie_home)
        .output()
        .map_err(|e| format!("Failed to execute java: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    
    log::debug!(target: "aunic::taie", "Tai-e stdout: {}", stdout);
    if !output.status.success() {
        log::error!(target: "aunic::taie", "Tai-e stderr: {}", stderr);
        return Err(format!("Tai-e method call analysis failed: {}", stderr));
    }

    let content = fs::read_to_string(output_file)
        .map_err(|e| format!("Failed to read output file: {}", e))?;

    let callees: Vec<String> = content
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect();

    Ok(callees)
}

fn file_path_to_package_name(source_root: &Path, file_path: &Path) -> String {
    let relative_path = file_path.strip_prefix(source_root)
        .unwrap_or(file_path);
    
    let package_parts: Vec<String> = relative_path
        .parent()
        .map(|p| {
            p.components()
                .filter_map(|c| c.as_os_str().to_str())
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    
    let class_name = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown");
    
    if package_parts.is_empty() {
        class_name.to_string()
    } else {
        format!("{}.{}", package_parts.join("."), class_name)
    }
}

fn build_method_signature_with_package(
    package_name: &str,
    method_name: &str,
    param_types: &[String],
    return_type: &str,
) -> String {
    let params = param_types.join(",");
    // Use bytecode-style format: <FullClassName: ReturnType MethodName(Params)>
    // package_name here is actually the full class name (e.g. com.github.tjake.jlama.tensor.SegmentedTensor)
    format!("<{}: {} {}({})>", package_name, return_type, method_name, params)
}

fn collect_java_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    
    if dir.is_dir() {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    files.extend(collect_java_files(&path));
                } else if path.extension().and_then(|s| s.to_str()) == Some("java") {
                    files.push(path);
                }
            }
        }
    }
    
    files
}

fn analyze_java_sources(
    source_root: &Path,
    package_prefix: &Mutex<String>,
    call_graph: &Mutex<Graph>,
    node_name_to_id: &Mutex<HashMap<String, aunic::NodeId>>,
) -> Result<serde_json::Value, String> {
    let java_files = collect_java_files(source_root);
    log::info!(target: "aunic::taie", "Found {} Java source files", java_files.len());
    
    let mut task = JavaSourceAnalysisTask::new();
    let mut file_id_counter: u32 = 1;
    
    for file_path in &java_files {
        let content = fs::read_to_string(file_path)
            .map_err(|e| format!("Failed to read file {:?}: {}", file_path, e))?;
        
        let file_id = FileId(file_id_counter);
        file_id_counter += 1;
        
        task.add_source_file(file_path.clone(), file_id, content);
    }
    
    let graph = call_graph.lock().unwrap();
    let mut node_index = aunic::NodeIndex::new(&graph);
    
    let total_before = graph.node_count();
    log::info!(target: "aunic::taie", "Source analysis: graph has {} nodes before task execution", total_before);
    
    let result = task.execute(&graph, &mut node_index)?;
    
    log::info!(target: "aunic::taie", "Source analysis task result: {} nodes added, {} nodes updated, {} edges added", 
        result.nodes_added, result.nodes_updated, result.edges_added);
    log::info!(target: "aunic::taie", "Source analysis: graph now has {} nodes", graph.node_count());
    
    let prefix = package_prefix.lock().unwrap();
    
    let mut methods_with_package = Vec::new();
    let method_type = NodeType::new("method");
    let methods = graph.find_nodes_by_type(&method_type);
    let mut name_to_id = node_name_to_id.lock().unwrap();
    
    let mut renamed_count = 0;
    
    for method in &methods {
        if method.source_location.is_some() {
            let file_id = method.source_location.as_ref().unwrap().file_id;
            
            let file_path = java_files.get((file_id.0 as usize).saturating_sub(1));
            
            if let Some(path) = file_path {
                let package_name = file_path_to_package_name(source_root, path);
                // Only add prefix if the package doesn't already start with it
                let full_package = if package_name.starts_with(&*prefix) {
                    package_name
                } else {
                    format!("{}{}", *prefix, package_name)
                };
                
                let parts: Vec<&str> = method.name.splitn(2, '(').collect();
                if parts.len() == 2 {
                    let method_name = parts[0];
                    let rest = parts[1];
                    
                    if let Some((params, return_type)) = rest.split_once("):") {
                        let param_types: Vec<String> = if params.is_empty() {
                            Vec::new()
                        } else {
                            params.split(',').map(|s| s.to_string()).collect()
                        };
                        
                        let full_signature = build_method_signature_with_package(
                            &full_package,
                            method_name,
                            &param_types,
                            return_type,
                        );
                        
                        // First, ensure the node is in name_to_id (for newly added source nodes)
                        let node_id = if let Some(existing_id) = name_to_id.get(&method.name).copied() {
                            existing_id
                        } else {
                            // New source node not yet in index - try to find by name in graph
                            let found = graph.find_nodes_by_name(&method.name);
                            if let Some(node) = found.first() {
                                name_to_id.insert(method.name.clone(), node.id);
                                node.id
                            } else {
                                continue;
                            }
                        };
                        
                        // Update the node name to full signature and register in name_to_id
                        graph.update_node_name(node_id, &full_signature);
                        name_to_id.remove(&method.name);
                        name_to_id.insert(full_signature.clone(), node_id);
                        renamed_count += 1;
                        
                        methods_with_package.push(serde_json::json!({
                            "original_signature": method.name,
                            "full_signature": full_signature,
                            "package": full_package,
                            "file": path.to_string_lossy(),
                        }));
                    }
                }
            }
        }
    }
    
    log::info!(target: "aunic::taie", "Source analysis: renamed {} nodes to full signatures, total {} nodes in graph", 
        renamed_count, graph.node_count());
    
    // Return ALL method nodes from the graph, not just newly added ones
    let all_methods: Vec<serde_json::Value> = graph.find_nodes_by_type(&NodeType::new("method"))
        .iter()
        .filter_map(|m| {
            // Only include methods that have a source_location (from source analysis)
            // or are in the name_to_id (from bytecode analysis)
            Some(serde_json::json!({
                "name": m.name,
                "has_source": m.source_location.is_some(),
            }))
        })
        .collect();
    
    log::info!(target: "aunic::taie", "Returning {} total method nodes from graph", all_methods.len());
    
    Ok(serde_json::json!({
        "files_analyzed": java_files.len(),
        "nodes_added": result.nodes_added,
        "nodes_updated": result.nodes_updated,
        "edges_added": result.edges_added,
        "methods_mapped": methods_with_package.len(),
        "methods": methods_with_package,
        "all_methods": all_methods,
    }))
}
