use std::collections::HashMap;

use crate::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
};

pub struct ExternalToolExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    executable: String,
    args: Vec<String>,
    working_directory: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExternalToolState {
    Uninitialized,
    Ready,
    Spawning,
    WaitingForConnection,
    WaitingForResponse,
    Yielded { yield_reason: String },
    Completed,
    Failed { error: String },
}

impl ExternalToolExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "external".to_string(),
            inputs: vec![],
            outputs: vec![
                DataDescriptor::new("fragments", DataType::Custom("graph_fragments".to_string())),
            ],
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
            executable: String::new(),
            args: Vec::new(),
            working_directory: String::new(),
        }
    }

    pub fn with_executable(mut self, executable: &str) -> Self {
        self.executable = executable.to_string();
        self
    }

    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }

    pub fn with_working_directory(mut self, wd: &str) -> Self {
        self.working_directory = wd.to_string();
        self
    }

    pub fn with_inputs(mut self, inputs: Vec<DataDescriptor>) -> Self {
        self.descriptor.inputs = inputs;
        self
    }

    pub fn with_outputs(mut self, outputs: Vec<DataDescriptor>) -> Self {
        self.descriptor.outputs = outputs;
        self
    }
}

impl Executor for ExternalToolExecutor {
    fn descriptor(&self) -> &ExecutorDescriptor {
        &self.descriptor
    }

    fn state(&self) -> &ExecutorState {
        &self.state
    }

    fn check(&mut self, _context: &TaskContext) -> CheckResult {
        self.state = ExecutorState::CheckingCache;
        self.state = ExecutorState::Ready;
        CheckResult::CacheMiss
    }

    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String> {
        self.state = ExecutorState::Running;

        if self.executable.is_empty() {
            self.state = ExecutorState::Failed("No executable configured".to_string());
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                "ExternalToolExecutor has no executable configured",
            ));
        }

        let mut command = std::process::Command::new(&self.executable);
        command
            .args(&self.args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());

        if !self.working_directory.is_empty() {
            command.current_dir(&self.working_directory);
        }

        for (key, value) in &context.task_config.params {
            command.arg(format!("--{}={}", key, value));
        }

        match command.output() {
            Ok(output) => {
                if output.status.success() {
                    self.state = ExecutorState::Completed;
                    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                    let mut artifacts = HashMap::new();
                    artifacts.insert("stdout".to_string(), stdout);
                    Ok(ExecutorOutput {
                        task_name: context.task_config.name.clone(),
                        success: true,
                        nodes_added: 0,
                        edges_added: 0,
                        error: None,
                        artifacts,
                    })
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                    self.state = ExecutorState::Failed(stderr.clone());
                    Ok(ExecutorOutput::failure(&context.task_config.name, &stderr))
                }
            }
            Err(e) => {
                self.state = ExecutorState::Failed(format!("{}", e));
                Ok(ExecutorOutput::failure(
                    &context.task_config.name,
                    &format!("Failed to spawn external tool: {}", e),
                ))
            }
        }
    }

    fn reset(&mut self) {
        self.state = ExecutorState::Ready;
    }
}
