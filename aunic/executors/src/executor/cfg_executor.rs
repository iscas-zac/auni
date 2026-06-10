use std::collections::HashMap;
use std::path::Path;

use crate::cfg_builder::{CCfgBuilder, JavaCfgBuilder};
use aunic::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};

pub struct CfgExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    c_builder: CCfgBuilder,
    java_builder: JavaCfgBuilder,
    cache: HashMap<String, u64>,
}

impl CfgExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "cfg".to_string(),
            inputs: vec![
                DataDescriptor::new("source", DataType::SourceCode {
                    languages: vec!["c".to_string(), "cpp".to_string(), "java".to_string()],
                }),
            ],
            outputs: vec![
                DataDescriptor::new("cfg_nodes", DataType::GraphNodes {
                    node_types: vec!["basic_block".to_string(), "instruction".to_string()],
                }),
                DataDescriptor::new("cfg_edges", DataType::GraphEdges {
                    relations: vec!["cf_true".to_string(), "cf_false".to_string(), "cf_unconditional".to_string(), "cf_switch".to_string(), "cf_default".to_string(), "cf_return_from_call".to_string(), "data_flow".to_string(), "contains".to_string(), "calls".to_string(), "entry_of".to_string(), "exit_of".to_string(), "throws".to_string(), "catches".to_string()],
                }),
            ],
            incremental: true,
            spawn_thread: false,
            environment: aunic::executor::EnvironmentConfig::default(),
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
            c_builder: CCfgBuilder::new(),
            java_builder: JavaCfgBuilder::new(),
            cache: HashMap::new(),
        }
    }

    fn detect_language(path: &Path) -> String {
        match path.extension().and_then(|e| e.to_str()) {
            Some("c") | Some("h") => "c".to_string(),
            Some("cpp") | Some("cxx") | Some("cc") | Some("hpp") => "cpp".to_string(),
            Some("java") => "java".to_string(),
            _ => "c".to_string(),
        }
    }
}

impl Executor for CfgExecutor {
    fn descriptor(&self) -> &ExecutorDescriptor {
        &self.descriptor
    }

    fn state(&self) -> &ExecutorState {
        &self.state
    }

    fn check(&mut self, context: &TaskContext) -> CheckResult {
        self.state = ExecutorState::CheckingCache;

        if !context.task_config.source.is_empty() {
            let source_path = std::path::PathBuf::from(&context.task_config.source);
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
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "cfg_execute({})", context.task_config.name
        ));
        self.state = ExecutorState::Running;

        let source_path = std::path::PathBuf::from(&context.task_config.source);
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
            Self::detect_language(&source_path)
        } else {
            context.task_config.language.clone()
        };

        let trace_id = &context.task_id;
        let command = format!("build-cfg {}: {}", language, source_path.display());
        let source_file_str = source_path.to_str();

        let cfgs = match language.as_str() {
            "c" => self.c_builder.build_cfg_from_c(&source_content, aunic::location::FileId(0), source_file_str),
            "cpp" | "c++" => self.c_builder.build_cfg_from_cpp(&source_content, aunic::location::FileId(0), source_file_str),
            "java" => self.java_builder.build_cfg(&source_content, aunic::location::FileId(0), source_file_str),
            _ => Err(format!("CfgExecutor does not support language '{}'", language)),
        };

        match cfgs {
            Ok(function_cfgs) => {
                let mut all_node_specs = Vec::new();
                let mut all_edge_specs = Vec::new();

                for cfg in &function_cfgs {
                    let (node_specs, edge_specs) = cfg.to_specs(trace_id, "cfg-builder");
                    all_node_specs.extend(node_specs);
                    all_edge_specs.extend(edge_specs);
                }

                let (nodes_added, edges_added) = context.blackboard.merge_batch(
                    all_node_specs,
                    all_edge_specs,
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

                let mut artifacts = HashMap::new();
                artifacts.insert("function_count".to_string(), function_cfgs.len().to_string());
                let total_bbs: usize = function_cfgs.iter().map(|c| c.blocks.len()).sum();
                let total_instrs: usize = function_cfgs.iter()
                    .map(|c| c.blocks.values().map(|b| b.instructions.len()).sum::<usize>())
                    .sum();
                artifacts.insert("basic_block_count".to_string(), total_bbs.to_string());
                artifacts.insert("instruction_count".to_string(), total_instrs.to_string());

                self.state = ExecutorState::Completed;
                Ok(ExecutorOutput {
                    task_name: context.task_config.name.clone(),
                    success: true,
                    nodes_added,
                    edges_added,
                    error: None,
                    artifacts,
                    provenance: Some(prov),
                })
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

    fn set_environment(&mut self, env: aunic::executor::EnvironmentConfig) {
        self.descriptor.environment = env;
    }

    fn set_inputs(&mut self, inputs: Vec<aunic::executor::DataDescriptor>) {
        self.descriptor.inputs = inputs;
    }

    fn set_outputs(&mut self, outputs: Vec<aunic::executor::DataDescriptor>) {
        self.descriptor.outputs = outputs;
    }
}
