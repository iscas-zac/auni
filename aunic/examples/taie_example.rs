use aunic::{LspServer, NotificationSender, Graph, NodeType, Relation, Confidence, Provenance};
use log::{Level, Metadata, Record};
use std::sync::{Arc, Mutex, OnceLock};
use serde_json::Value;
use std::process::Command;
use std::fs;
use std::path::Path;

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
    
    let call_graph = Arc::new(Mutex::new(Graph::new()));
    let node_name_to_id = Arc::new(Mutex::new(std::collections::HashMap::new()));

    LspServer::new()
        .on_start(|sender| {
            set_logger_sender(sender);
            log::info!(target: "aunic::taie", "TAIE LSP server started");
        })
        .on_action("setTaieJarPath", {
            let taie_jar_path = taie_jar_path.clone();
            move |params: Value, _ctx: &aunic::ActionContext| {
                if let Some(jar_path) = params.get("jarPath").and_then(|p| p.as_str()) {
                    *taie_jar_path.lock().unwrap() = jar_path.to_string();
                    log::info!(target: "aunic::taie", "Set TAIE jar path: {}", jar_path);
                    Some(serde_json::json!({
                        "success": true,
                        "message": format!("Set TAIE jar path to: {}", jar_path)
                    }))
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": "Invalid jar path provided"
                    }))
                }
            }
        })
        .on_action("setTaieJarPathAuto", {
            let taie_jar_path = taie_jar_path.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                let workspace_root = std::env::current_dir()
                    .unwrap_or_else(|_| Path::new("/home/zhangchi/auni/auni_pixi").to_path_buf());
                
                let possible_jars = vec![
                    workspace_root.join("analyzed_projects").join("Jlama").join("jlama-core").join("target").join("jlama-core-0.9.0-beta.jar"),
                    Path::new("/home/zhangchi/auni/auni_pixi/analyzed_projects/Jlama/jlama-core/target/jlama-core-0.9.0-beta.jar").to_path_buf(),
                ];
                
                for jar_path in possible_jars {
                    if jar_path.exists() {
                        let jar_str = jar_path.to_string_lossy().to_string();
                        *taie_jar_path.lock().unwrap() = jar_str.clone();
                        log::info!(target: "aunic::taie", "Auto-set TAIE jar path: {}", jar_str);
                        return Some(serde_json::json!({
                            "success": true,
                            "message": format!("Auto-set TAIE jar path to: {}", jar_str),
                            "jarPath": jar_str
                        }));
                    }
                }
                
                Some(serde_json::json!({
                    "success": false,
                    "message": "Could not find jlama-core-0.9.0-beta.jar"
                }))
            }
        })
        .on_action("getAllFunctions", {
            let taie_jar_path = taie_jar_path.clone();
            let taie_home = taie_home.clone();
            move |_params: Value, _ctx: &aunic::ActionContext| {
                log::info!(target: "aunic::taie", "getAllFunctions action called");
                let jar_path = taie_jar_path.lock().unwrap();
                if jar_path.is_empty() {
                    return Some(serde_json::json!({
                        "success": false,
                        "message": "TAIE jar path not set. Please call setTaieJarPath first."
                    }));
                }

                match list_methods_with_taie(&jar_path, &taie_home) {
                    Ok(methods) => {
                        log::info!(target: "aunic::taie", "Found {} methods", methods.len());
                        Some(serde_json::json!({
                            "success": true,
                            "functions": methods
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
        .on_action("analyzeMethodCalls", {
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
                                
                                graph.create_edge(caller_id, callee_id, Relation::Calls, Confidence::Accurate, prov.clone());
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
        .on_action("getFunctionCalls", {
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
