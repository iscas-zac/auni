use crate::worker_manager::ToolConfig;
use crate::{log_event, log_tool_start, log_tool_stop, log_tool_ready, log_request, log_response};
use std::collections::HashMap;
use std::io::{Write, BufRead};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

trait Tool {
    fn start(&mut self) -> Result<(), String>;
    fn communicate(&mut self, message: &str) -> Result<String, String>;
    fn stop(&mut self) -> Result<(), String>;
}

struct BasicToolInstance {
    config: ToolConfig,
    process: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<std::io::BufReader<ChildStdout>>,
}

impl Tool for BasicToolInstance {
    fn start(&mut self) -> Result<(), String> {
        let mut command = std::process::Command::new(&self.config.executable);
        
        command
            .args(&self.config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(&self.config.working_directory);
        
        let mut child = command
            .spawn()
            .map_err(|e| format!("Failed to start tool {}: {}", self.config.name, e))?;
        
        log_tool_ready!(&self.config.name, child.id());
        
        let stdin = child.stdin.take().ok_or("Failed to get stdin")?;
        let stdout = child.stdout.take().ok_or("Failed to get stdout")?;
        let mut reader = std::io::BufReader::new(stdout);
        
        let mut buffer = String::new();
        loop {
            match reader.read_line(&mut buffer) {
                Ok(n) if n > 0 => {
                    let line = buffer.trim().to_string();
                    log_event!(debug, "aunic::tool", "Tool output: {}", line);
                    if line.contains("started, waiting for input") {
                        break;
                    }
                    buffer.clear();
                },
                Ok(_) => break,
                Err(e) => {
                    return Err(format!("Error reading tool output: {}", e));
                }
            }
        }
        
        self.process = Some(child);
        self.stdin = Some(stdin);
        self.stdout = Some(reader);
        
        Ok(())
    }
    
    fn communicate(&mut self, message: &str) -> Result<String, String> {
        if let Some(stdin) = &mut self.stdin {
            log_request!(&self.config.name, message);
            writeln!(stdin, "{}", message).map_err(|e| format!("Failed to send message: {}", e))?;
            stdin.flush().map_err(|e| format!("Failed to flush: {}", e))?;
        } else {
            return Err("Tool stdin not available".to_string());
        }

        if let Some(stdout) = &mut self.stdout {
            log_event!(debug, "aunic::tool", "Waiting for response from {}", self.config.name);
            let mut buffer = String::new();
            loop {
                match stdout.read_line(&mut buffer) {
                    Ok(n) if n > 0 => {
                        let line = buffer.trim().to_string();
                        log_response!(&self.config.name, &line);
                        if line.contains("[AUNIC] pong") {
                            return Ok(line);
                        }
                        buffer.clear();
                    }
                    Ok(_) => {
                        return Err("No more input from tool".to_string());
                    }
                    Err(e) => {
                        return Err(format!("Error reading response: {}", e));
                    }
                }
            }
        } else {
            Err("Tool stdout not available".to_string())
        }
    }

    fn stop(&mut self) -> Result<(), String> {
        if let Some(mut process) = self.process.take() {
            if let Some(stdin) = &mut self.stdin {
                let _ = writeln!(stdin, "exit");
                let _ = stdin.flush();
            }
            
            match process.wait() {
                Ok(status) => log_event!(info, "aunic::tool", "Tool {} exited with status: {}", self.config.name, status),
                Err(e) => {
                    log_event!(warn, "aunic::tool", "Error waiting for tool {}: {}, trying to kill", self.config.name, e);
                    let _ = process.kill();
                }
            }
        }
        
        self.stdin = None;
        self.stdout = None;
        
        Ok(())
    }
}

pub struct Scheduler {
    tools: HashMap<String, Box<dyn Tool>>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
        }
    }

    pub fn add(&mut self, tool_name: String, tool_config: ToolConfig) {
        self.tools.insert(
            tool_name,
            Box::new(BasicToolInstance {
                config: tool_config,
                process: None,
                stdin: None,
                stdout: None,
            }),
        );
    }

    pub fn start_tools(&mut self) -> Result<(), String> {
        for (tool_name, tool_instance) in &mut self.tools {
            log_tool_start!(tool_name);
            tool_instance.start()?;
        }
        Ok(())
    }

    pub fn stop_tools(&mut self) -> Result<(), String> {
        for (tool_name, tool_instance) in &mut self.tools {
            log_tool_stop!(tool_name);
            tool_instance.stop()?;
        }
        Ok(())
    }

    pub fn make_request(&mut self) -> Result<(), String> {
        Ok(())
    }

    pub fn wait_for_response(&mut self) -> Result<String, String> {
        self.communicate("ping")
    }

    fn communicate(&mut self, message: &str) -> Result<String, String> {
        if let Some((_, tool_instance)) = self.tools.iter_mut().next() {
            tool_instance.communicate(message)
        } else {
            Err("No tools added".to_string())
        }
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}
