use std::collections::HashMap;
use std::path::Path;

use crate::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use crate::treesitter::JavaSourceAnalyzer;
use crate::orchestrator::FragmentNode;

pub struct JavaExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    analyzer: JavaSourceAnalyzer,
    cache: HashMap<String, u64>,
}

impl JavaExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "java".to_string(),
            inputs: vec![
                DataDescriptor::new("source", DataType::SourceCode { languages: vec!["java".to_string()] }),
            ],
            outputs: vec![
                DataDescriptor::new("nodes", DataType::GraphNodes {
                    node_types: vec!["method".to_string(), "class".to_string(), "field".to_string()],
                }),
                DataDescriptor::new("edges", DataType::GraphEdges {
                    relations: vec!["calls".to_string(), "contains".to_string(), "references".to_string()],
                }),
            ],
            incremental: false,
            spawn_thread: false,
            environment: crate::executor::EnvironmentConfig::default(),
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
            analyzer: JavaSourceAnalyzer::new(),
            cache: HashMap::new(),
        }
    }

    fn resolve_source_path(source: &str, params: &HashMap<String, String>) -> std::path::PathBuf {
        let path = std::path::PathBuf::from(source);
        if path.is_absolute() {
            path
        } else if let Some(wd) = params.get("working_directory") {
            std::path::PathBuf::from(wd).join(source)
        } else {
            path
        }
    }
}

impl Executor for JavaExecutor {
    fn descriptor(&self) -> &ExecutorDescriptor {
        &self.descriptor
    }

    fn state(&self) -> &ExecutorState {
        &self.state
    }

    fn check(&mut self, context: &TaskContext) -> CheckResult {
        self.state = ExecutorState::CheckingCache;

        if !context.task_config.source.is_empty() {
            let source_path = Self::resolve_source_path(
                &context.task_config.source,
                &context.task_config.params,
            );
            if let Ok(metadata) = std::fs::metadata(&source_path) {
                if let Ok(modified) = metadata.modified() {
                    let mtime = modified
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    if let Some(&cached) = self.cache.get(&context.task_id) {
                        if cached == mtime {
                            self.state = ExecutorState::Ready;
                            return CheckResult::CacheHit;
                        }
                    }
                }
            }
        }

        self.state = ExecutorState::Ready;
        CheckResult::CacheMiss
    }

    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String> {
        let _timer = crate::perf::ScopeTimer::new(format!(
            "java_execute({})", context.task_config.name
        ));
        self.state = ExecutorState::Running;

        let source_path = Self::resolve_source_path(
            &context.task_config.source,
            &context.task_config.params,
        );

        let source_content = match std::fs::read_to_string(&source_path) {
            Ok(c) => c,
            Err(e) => {
                self.state = ExecutorState::Failed(format!("{}", e));
                return Ok(ExecutorOutput::failure(
                    &context.task_config.name,
                    &format!("Failed to read source file {:?}: {}", source_path, e),
                ));
            }
        };

        let language = if context.task_config.language.is_empty() {
            "java".to_string()
        } else {
            context.task_config.language.clone()
        };

        if language != "java" {
            self.state = ExecutorState::Failed(format!("Unsupported language: {}", language));
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                &format!("JavaExecutor does not support language '{}'", language),
            ));
        }

        let trace_id = &context.task_id;
        let command = format!("parse java: {}", source_path.display());

        match self.analyzer.parse_java_to_fragments(&source_content, trace_id) {
            Ok((nodes, edges)) => {
                let (nodes_added, edges_added) = context.blackboard.merge_fragment(
                    trace_id,
                    nodes,
                    edges,
                );

                if !context.task_config.source.is_empty() {
                    if let Ok(metadata) = std::fs::metadata(&source_path) {
                        if let Ok(modified) = metadata.modified() {
                            let mtime = modified
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs();
                            self.cache.insert(context.task_id.clone(), mtime);
                        }
                    }
                }

                let prov = build_provenance(
                    &self.descriptor.name,
                    &self.descriptor.version,
                    &self.descriptor.executor_type,
                    &command,
                    Some(&source_path),
                    &context.dependency_provenances,
                );

                self.state = ExecutorState::Completed;
                Ok(ExecutorOutput::success(&context.task_config.name, nodes_added, edges_added)
                    .with_provenance(prov))
            }
            Err(e) => {
                self.state = ExecutorState::Failed(e.clone());
                Ok(ExecutorOutput::failure(&context.task_config.name, &e))
            }
        }
    }

    fn reset(&mut self) {
        self.state = ExecutorState::Ready;
        self.cache.clear();
    }

    fn set_incremental(&mut self, incremental: bool) {
        self.descriptor.incremental = incremental;
    }

    fn set_spawn_thread(&mut self, spawn_thread: bool) {
        self.descriptor.spawn_thread = spawn_thread;
    }

    fn set_environment(&mut self, env: crate::executor::EnvironmentConfig) {
        self.descriptor.environment = env;
    }

    fn set_inputs(&mut self, inputs: Vec<crate::executor::DataDescriptor>) {
        self.descriptor.inputs = inputs;
    }

    fn set_outputs(&mut self, outputs: Vec<crate::executor::DataDescriptor>) {
        self.descriptor.outputs = outputs;
    }
}
