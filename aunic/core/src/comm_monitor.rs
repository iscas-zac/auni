use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use chrono::Local;
use serde::Serialize;

pub struct CommMonitor {
    grpc_log_file: Mutex<Option<std::fs::File>>,
    lsp_log_file: Mutex<Option<std::fs::File>>,
    enabled: Mutex<bool>,
}

impl CommMonitor {
    pub fn new(log_dir: &Path) -> Self {
        let grpc_path = log_dir.join("comm_grpc.log");
        let lsp_path = log_dir.join("comm_lsp.log");
        
        Self {
            grpc_log_file: Mutex::new(Self::create_log_file(&grpc_path)),
            lsp_log_file: Mutex::new(Self::create_log_file(&lsp_path)),
            enabled: Mutex::new(true),
        }
    }

    fn create_log_file(path: &PathBuf) -> Option<std::fs::File> {
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            Ok(file) => {
                eprintln!("[CommMonitor] Log file created at: {}", path.display());
                log::info!(target: "aunic::comm_monitor", "Log file created at: {}", path.display());
                Some(file)
            }
            Err(e) => {
                eprintln!("[CommMonitor] Failed to create log file at {}: {}", path.display(), e);
                log::error!(target: "aunic::comm_monitor", "Failed to create log file at {}: {}", path.display(), e);
                None
            }
        }
    }

    pub fn enable(&self) {
        if let Ok(mut e) = self.enabled.lock() {
            *e = true;
        }
    }

    pub fn disable(&self) {
        if let Ok(mut e) = self.enabled.lock() {
            *e = false;
        }
    }

    fn is_enabled(&self) -> bool {
        self.enabled.lock().map(|e| *e).unwrap_or(false)
    }

    fn write_grpc(&self, direction: &str, content: &str) {
        if !self.is_enabled() {
            return;
        }
        
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let log_message = format!("[{}] [gRPC {}] {}", timestamp, direction, content);
        
        eprintln!("{}", log_message);
        
        if let Ok(mut file) = self.grpc_log_file.lock() {
            if let Some(f) = file.as_mut() {
                let _ = f.write_all(format!("{}\n", log_message).as_bytes());
                let _ = f.flush();
            }
        }
    }

    fn write_lsp(&self, direction: &str, content: &str) {
        if !self.is_enabled() {
            return;
        }
        
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let log_message = format!("[{}] [LSP {}] {}", timestamp, direction, content);
        
        eprintln!("{}", log_message);
        
        if let Ok(mut file) = self.lsp_log_file.lock() {
            if let Some(f) = file.as_mut() {
                let _ = f.write_all(format!("{}\n", log_message).as_bytes());
                let _ = f.flush();
            }
        }
    }

    pub fn log_worker_message(&self, worker_id: &str, msg: &crate::pb::WorkerMessage) {
        let content = format_worker_message(worker_id, msg);
        self.write_grpc("WORKER -> ORCH", &content);
    }

    pub fn log_orchestration_message(&self, worker_id: &str, msg: &crate::pb::OrchestrationMessage) {
        let content = format_orchestration_message(worker_id, msg);
        self.write_grpc("ORCH -> WORKER", &content);
    }

    pub fn log_lsp_message(&self, direction: &str, message: &str) {
        self.write_lsp(direction, message);
    }

    pub fn log_lsp_request(&self, method: &str, params: &serde_json::Value) {
        let content = format_lsp_request(method, params);
        self.write_lsp("CLIENT -> SERVER", &content);
    }

    pub fn log_lsp_response(&self, method: &str, result: &serde_json::Value) {
        let content = format_lsp_response(method, result);
        self.write_lsp("SERVER -> CLIENT", &content);
    }

    pub fn log_lsp_notification(&self, method: &str, params: &serde_json::Value) {
        let content = format_lsp_notification(method, params);
        self.write_lsp("CLIENT -> SERVER", &content);
    }

    pub fn log_lsp_server_notification(&self, method: &str, params: &serde_json::Value) {
        let content = format_lsp_server_notification(method, params);
        self.write_lsp("SERVER -> CLIENT", &content);
    }
}

fn format_worker_message(worker_id: &str, msg: &crate::pb::WorkerMessage) -> String {
    let mut parts = vec![format!("worker_id={}", worker_id)];
    
    if let Some(ref payload) = msg.payload {
        use crate::pb::worker_message::Payload;
        match payload {
            Payload::Ready(ready) => {
                parts.push(format!(
                    "Ready(engine_version={}, max_concurrent_tasks={})",
                    ready.engine_version, ready.max_concurrrent_tasks
                ));
            }
            Payload::Yield(yield_msg) => {
                parts.push(format!(
                    "Yield(trace_id={}, current_function={}, reason={})",
                    yield_msg.trace_id, yield_msg.current_function, yield_msg.yield_reason
                ));
            }
            Payload::Fragment(fragment) => {
                let node_summary = fragment.nodes.iter()
                    .map(|n| format!("{{id={}, name={}, type={}, attrs={}}}", 
                        n.id, n.attributes.get("name").unwrap_or(&"".to_string()).to_string(), n.node_type, n.attributes.len()))
                    .collect::<Vec<_>>()
                    .join(", ");
                
                let edge_summary = fragment.edges.iter()
                    .map(|e| format!("{{from={}, to={}, rel={}}}", 
                        e.from, e.to, e.relation))
                    .collect::<Vec<_>>()
                    .join(", ");
                
                parts.push(format!(
                    "Fragment(trace_id={}, {} nodes, {} edges)",
                    fragment.trace_id, fragment.nodes.len(), fragment.edges.len()
                ));
                
                if !fragment.nodes.is_empty() {
                    parts.push(format!("  Nodes: {}", node_summary));
                }
                if !fragment.edges.is_empty() {
                    parts.push(format!("  Edges: {}", edge_summary));
                }
            }
            Payload::Completed(completed) => {
                parts.push(format!(
                    "Completed(trace_id={}, success={}, message={})",
                    completed.trace_id, 
                    completed.success,
                    if completed.success { 
                        &completed.simple_text 
                    } else { 
                        &completed.error_message 
                    }
                ));
            }
            Payload::Log(log) => {
                let level = match log.level {
                    0 => "INFO",
                    1 => "WARN",
                    2 => "ERROR",
                    _ => "UNKNOWN",
                };
                parts.push(format!("Log(level={}, message={})", level, log.message));
            }
        }
    }
    
    parts.join("\n  ")
}

fn format_orchestration_message(worker_id: &str, msg: &crate::pb::OrchestrationMessage) -> String {
    let mut parts = vec![format!("trace_id={}", msg.trace_id)];
    
    if let Some(ref payload) = msg.payload {
        use crate::pb::orchestration_message::Payload;
        match payload {
            Payload::StartTask(task) => {
                let params_str = task.parameters.iter()
                    .map(|(k, v)| format!("{}={}", k, v))
                    .collect::<Vec<_>>()
                    .join(", ");
                
                parts.push(format!(
                    "StartTask(interaction_type={}, params={{}})",
                    task.interaction_type,
                ));
                
                if !task.parameters.is_empty() {
                    parts.push(format!("  Parameters: {}", params_str));
                }
            }
            Payload::ResumeTask(resume) => {
                parts.push(format!(
                    "ResumeTask(target_function={})",
                    resume.target_function
                ));
            }
            Payload::Shutdown(shutdown) => {
                parts.push(format!(
                    "Shutdown(reason={})",
                    shutdown.reason
                ));
            }
        }
    }
    
    format!("worker={}\n  {}", worker_id, parts.join("\n  "))
}

fn format_lsp_request(method: &str, params: &serde_json::Value) -> String {
    let params_str = match params {
        serde_json::Value::Object(obj) if obj.is_empty() => "{}".to_string(),
        _ => serde_json::to_string_pretty(params).unwrap_or_else(|_| params.to_string()),
    };
    
    format!("Request(method={})\n  Params: {}", method, params_str)
}

fn format_lsp_response(method: &str, result: &serde_json::Value) -> String {
    let result_str = match result {
        serde_json::Value::Null => "null".to_string(),
        serde_json::Value::Object(obj) if obj.is_empty() => "{}".to_string(),
        _ => {
            let json_str = serde_json::to_string_pretty(result).unwrap_or_else(|_| result.to_string());
            if json_str.len() > 2000 {
                format!("{}...(truncated)", &json_str[..2000])
            } else {
                json_str
            }
        }
    };
    
    format!("Response(method={})\n  Result: {}", method, result_str)
}

fn format_lsp_notification(method: &str, params: &serde_json::Value) -> String {
    let params_str = match params {
        serde_json::Value::Object(obj) if obj.is_empty() => "{}".to_string(),
        _ => serde_json::to_string_pretty(params).unwrap_or_else(|_| params.to_string()),
    };
    
    format!("Notification(method={})\n  Params: {}", method, params_str)
}

fn format_lsp_server_notification(method: &str, params: &serde_json::Value) -> String {
    let params_str = match params {
        serde_json::Value::Object(obj) if obj.is_empty() => "{}".to_string(),
        _ => serde_json::to_string_pretty(params).unwrap_or_else(|_| params.to_string()),
    };
    
    format!("ServerNotification(method={})\n  Params: {}", method, params_str)
}

impl Default for CommMonitor {
    fn default() -> Self {
        Self::new(Path::new("./logs"))
    }
}

impl Drop for CommMonitor {
    fn drop(&mut self) {
        if let Ok(mut file) = self.grpc_log_file.lock() {
            if let Some(f) = file.as_mut() {
                let _ = f.flush();
            }
        }
        if let Ok(mut file) = self.lsp_log_file.lock() {
            if let Some(f) = file.as_mut() {
                let _ = f.flush();
            }
        }
    }
}