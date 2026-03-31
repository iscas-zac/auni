use std::collections::HashMap;
use std::io::{BufReader, BufRead, Result, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Deserialize, Clone)]
pub struct ExpectConfig {
    #[serde(rename = "type")]
    pub expect_type: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct InteractionConfig {
    pub description: String,
    pub send: String,
    pub expect: ExpectConfig,
    #[serde(default)]
    pub params: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ToolConfig {
    pub name: String,
    pub version: String,
    pub executable: String,
    pub port_string: String,
    pub args: Vec<String>,
    pub working_directory: String,
    pub stop_method: String,
    #[serde(default)]
    pub interactions: HashMap<String, InteractionConfig>,
    #[serde(flatten)]
    pub other_config: HashMap<String, toml::Value>,
}

impl ToolConfig {
    pub fn get_interaction(&self, name: &str) -> Option<&InteractionConfig> {
        self.interactions.get(name)
    }

    pub fn list_interactions(&self) -> Vec<&String> {
        self.interactions.keys().collect()
    }
}

pub struct WorkerHandle {
    worker_id: String,
    process: Option<Child>,
    stdin: Option<ChildStdin>,
}

impl WorkerHandle {
    pub fn force_kill(&mut self) -> Result<()> {
        if let Some(process) = &mut self.process {
            process.kill()?;
        }
        Ok(())
    }

    pub fn is_alive(&mut self) -> bool {
        if let Some(process) = &mut self.process {
            match process.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) => false,
                Err(_) => false,
            }
        } else {
            false
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        if let Some(stdin) = &mut self.stdin {
            let _ = writeln!(stdin, "exit");
            let _ = stdin.flush();
        }
        if let Some(mut process) = self.process.take() {
            let _ = process.wait();
        }
    }
}

pub struct WorkerManager {
    tool_registry: HashMap<String, ToolConfig>,
    active_workers: HashMap<String, WorkerHandle>,
    port: u16,
}

impl WorkerManager {
    pub fn new(port: u16) -> Self {
        Self {
            tool_registry: HashMap::new(),
            active_workers: HashMap::new(),
            port,
        }
    }

    pub fn from_config<P: AsRef<Path>>(port: u16, path: P) -> std::result::Result<Self, String> {
        let mut manager = Self::new(port);
        manager.load_config(path)?;
        Ok(manager)
    }

    pub fn load_config<P: AsRef<Path>>(&mut self, path: P) -> std::result::Result<(), String> {
        use std::fs::File;
        use std::io::Read;

        let mut file = File::open(&path)
            .map_err(|e| format!("Failed to open config file: {}", e))?;
        let mut content = String::new();
        file.read_to_string(&mut content)
            .map_err(|e| format!("Failed to read config file: {}", e))?;

        let config: Config = toml::from_str(&content)
            .map_err(|e| format!("Failed to parse config file: {}", e))?;

        for (tool_name, tool_config) in config.tools {
            log::info!(target: "aunic::worker_manager", "Loaded tool '{}' with {} interactions", tool_name, tool_config.interactions.len());
            self.tool_registry.insert(tool_name, tool_config);
        }

        Ok(())
    }

    pub fn get_tool_config(&self, tool_name: &str) -> Option<&ToolConfig> {
        self.tool_registry.get(tool_name)
    }

    pub fn get_interaction(&self, tool_name: &str, interaction_name: &str) -> Option<&InteractionConfig> {
        self.tool_registry.get(tool_name)?.get_interaction(interaction_name)
    }

    pub fn is_worker_alive(&mut self, tool_name: &str) -> bool {
        if let Some(handle) = self.active_workers.get_mut(tool_name) {
            handle.is_alive()
        } else {
            false
        }
    }

    pub fn spawn_worker_if_needed(&mut self, tool_name: &str) -> std::result::Result<String, String> {
        if self.is_worker_alive(tool_name) {
            return Ok(format!("{} (already running)", tool_name));
        }

        self.spawn_worker_by_name(tool_name)
    }

    fn spawn_worker_by_name(&mut self, tool_name: &str) -> std::result::Result<String, String> {
        let config = self.tool_registry.get(tool_name)
            .cloned()
            .ok_or_else(|| format!("Tool '{}' not found in registry", tool_name))?;

        self.spawn_worker(tool_name, &config)
    }

    fn spawn_worker(&mut self, tool_name: &str, config: &ToolConfig) -> std::result::Result<String, String> {
        let mut command = std::process::Command::new(&config.executable);

        let port_arg = config.port_string.replace("{}", &self.port.to_string());
        let port_arg_for_log = port_arg.clone();

        command
            .args(&config.args)
            .arg(&port_arg)
            .arg(format!("--worker-id={}", tool_name))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command.spawn()
            .map_err(|e| format!("Failed to spawn worker: {}", e))?;
        let worker_id = format!("worker-{}", child.id());

        log::info!(target: "aunic::worker_manager", "[{}] Spawning worker '{}' with command: {} {:?} {} --worker-id={}",
            worker_id, tool_name, config.executable, config.args, port_arg_for_log, tool_name);

        let stdin = child.stdin.take();

        if let Some(stdout) = child.stdout.take() {
            let wid = worker_id.clone();
            let tid = tool_name.to_string();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut buffer = String::new();
                loop {
                    match reader.read_line(&mut buffer) {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = buffer.trim_end();
                            if !trimmed.is_empty() {
                                log::info!(target: "aunic::worker_manager", "[{}][{}] stdout: {}", wid, tid, trimmed);
                            }
                            buffer.clear();
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        if let Some(stderr) = child.stderr.take() {
            let wid = worker_id.clone();
            let tid = tool_name.to_string();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut buffer = String::new();
                loop {
                    match reader.read_line(&mut buffer) {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = buffer.trim_end();
                            if !trimmed.is_empty() {
                                log::warn!(target: "aunic::worker_manager", "[{}][{}] stderr: {}", wid, tid, trimmed);
                            }
                            buffer.clear();
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        self.active_workers.insert(tool_name.to_string(), WorkerHandle {
            worker_id: worker_id.clone(),
            process: Some(child),
            stdin,
        });

        log::info!(target: "aunic::worker_manager", "[{}] Worker '{}' spawned successfully", worker_id, tool_name);

        Ok(worker_id)
    }

    pub fn shutdown_all(&mut self) {
        for (_, handle) in &mut self.active_workers {
            let _ = handle.force_kill();
        }
    }

    pub fn list_tools(&self) -> Vec<&String> {
        self.tool_registry.keys().collect()
    }

    pub fn list_workers_with_status(&mut self) -> Vec<WorkerInfo> {
        let names: Vec<String> = self.tool_registry.keys().cloned().collect();
        
        let mut result = Vec::new();
        for name in names {
            let status = if self.is_worker_alive(&name) {
                WorkerStatus::Online
            } else {
                WorkerStatus::Offline
            };
            
            let config = self.tool_registry.get(&name).unwrap();
            let interactions: Vec<String> = config.interactions.keys().cloned().collect();
            result.push(WorkerInfo {
                name,
                version: config.version.clone(),
                status,
                executable: config.executable.clone(),
                args: config.args.clone(),
                working_directory: config.working_directory.clone(),
                interactions,
            });
        }
        result
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WorkerInfo {
    pub name: String,
    pub version: String,
    pub status: WorkerStatus,
    pub executable: String,
    pub args: Vec<String>,
    pub working_directory: String,
    pub interactions: Vec<String>,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub enum WorkerStatus {
    Online,
    Offline,
}

impl std::fmt::Display for WorkerStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkerStatus::Online => write!(f, "online"),
            WorkerStatus::Offline => write!(f, "offline"),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Config {
    tools: HashMap<String, ToolConfig>,
}
