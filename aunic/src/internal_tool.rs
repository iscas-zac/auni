use std::collections::HashMap;
use std::sync::Arc;
use std::path::Path;

use serde::Deserialize;
use crate::orchestrator::GlobalBlackboard;
use crate::worker_manager::{ToolConfig, InternalTaskConfig};
use crate::treesitter::CppSourceAnalyzer;

#[derive(Debug, Clone, serde::Serialize)]
pub struct InternalTaskResult {
    pub task_name: String,
    pub source: String,
    pub language: String,
    pub nodes_added: usize,
    pub edges_added: usize,
    pub success: bool,
    pub error: Option<String>,
}

pub struct InternalToolExecutor {
    blackboard: Arc<GlobalBlackboard>,
    c_cpp_analyzer: CppSourceAnalyzer,
}

impl InternalToolExecutor {
    pub fn new(blackboard: Arc<GlobalBlackboard>) -> Self {
        Self {
            blackboard,
            c_cpp_analyzer: CppSourceAnalyzer::new(),
        }
    }

    pub fn execute_tool(&mut self, config: &ToolConfig) -> Result<Vec<InternalTaskResult>, String> {
        if !config.is_internal() {
            return Err(format!("Tool '{}' is not an internal tool", config.name));
        }

        if config.tasks.is_empty() {
            return Err(format!("Internal tool '{}' has no tasks defined", config.name));
        }

        let mut results = Vec::new();
        for task in &config.tasks {
            let result = self.execute_task(task, config);
            results.push(result);
        }

        Ok(results)
    }

    pub fn execute_task(&mut self, task: &InternalTaskConfig, config: &ToolConfig) -> InternalTaskResult {
        let source_path = config.resolve_source_path(&task.source);

        let source_content = match std::fs::read_to_string(&source_path) {
            Ok(content) => content,
            Err(e) => {
                return InternalTaskResult {
                    task_name: task.name.clone(),
                    source: task.source.clone(),
                    language: task.language.clone(),
                    nodes_added: 0,
                    edges_added: 0,
                    success: false,
                    error: Some(format!("Failed to read source file {:?}: {}", source_path, e)),
                };
            }
        };

        let language = if task.language.is_empty() {
            Self::detect_language(&source_path)
        } else {
            task.language.clone()
        };

        let trace_id = format!("{}-{}", config.name, task.name);

        let parse_result = match language.as_str() {
            "c" => self.c_cpp_analyzer.parse_c_to_fragments(&source_content, &trace_id),
            "cpp" | "c++" => self.c_cpp_analyzer.parse_cpp_to_fragments(&source_content, &trace_id),
            _ => Err(format!("Unsupported language '{}' for internal task", language)),
        };

        match parse_result {
            Ok((nodes, edges)) => {
                let (nodes_added, edges_added) = self.blackboard.merge_fragment(&trace_id, nodes, edges);
                InternalTaskResult {
                    task_name: task.name.clone(),
                    source: task.source.clone(),
                    language,
                    nodes_added,
                    edges_added,
                    success: true,
                    error: None,
                }
            }
            Err(e) => {
                InternalTaskResult {
                    task_name: task.name.clone(),
                    source: task.source.clone(),
                    language,
                    nodes_added: 0,
                    edges_added: 0,
                    success: false,
                    error: Some(e),
                }
            }
        }
    }

    fn detect_language(path: &Path) -> String {
        match path.extension().and_then(|e| e.to_str()) {
            Some("c") | Some("h") => "c".to_string(),
            Some("cpp") | Some("cxx") | Some("cc") | Some("hpp") | Some("hxx") | Some("hh") => "cpp".to_string(),
            Some("java") => "java".to_string(),
            Some("rs") => "rust".to_string(),
            Some("py") => "python".to_string(),
            _ => "unknown".to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Config {
    tools: HashMap<String, ToolConfig>,
}

pub fn load_and_execute_internal_tools(
    toml_path: &Path,
    blackboard: Arc<GlobalBlackboard>,
) -> Result<Vec<InternalTaskResult>, String> {
    let content = std::fs::read_to_string(toml_path)
        .map_err(|e| format!("Failed to read config: {}", e))?;

    let config: Config = toml::from_str(&content)
        .map_err(|e| format!("Failed to parse config: {}", e))?;

    let mut executor = InternalToolExecutor::new(blackboard);
    let mut all_results = Vec::new();

    for (_, tool_config) in config.tools {
        if tool_config.is_internal() {
            let results = executor.execute_tool(&tool_config)?;
            all_results.extend(results);
        }
    }

    Ok(all_results)
}
