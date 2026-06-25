pub mod java_executor;
pub mod cpp_executor;
pub mod jni_linker_executor;
pub mod graph_search_executor;
pub mod external_tool_executor;
pub mod cfg_executor;
pub mod cfg_intra_path;
pub mod cfg_inter_path;
pub mod cfg_jni_resolver;
pub mod cfg_path_executor;
pub mod cfg_feasibility;
pub mod pointsto_executor;
pub mod pointsto_verifier;

pub use java_executor::JavaExecutor;
pub use cpp_executor::CppExecutor;
pub use jni_linker_executor::JniLinkerExecutor;
pub use graph_search_executor::GraphSearchExecutor;
pub use external_tool_executor::ExternalToolExecutor;
pub use cfg_executor::CfgExecutor;
pub use cfg_path_executor::CfgPathExecutor;
pub use cfg_feasibility::CfgFeasibilityExecutor;
pub use pointsto_executor::PointsToExecutor;

use std::collections::HashMap;

use serde::Deserialize;

use aunic::executor::{
    Executor, ExecutorTaskConfig, DataDescriptor, EnvironmentConfig,
    ExecutorRegistry,
};

#[derive(Debug, Deserialize)]
pub struct ExecutorConfig {
    pub name: String,
    pub version: String,
    #[serde(rename = "type")]
    pub executor_type: String,
    #[serde(default)]
    pub inputs: HashMap<String, DataDescriptor>,
    #[serde(default)]
    pub outputs: HashMap<String, DataDescriptor>,
    #[serde(default)]
    pub tasks: Vec<ExecutorTaskConfig>,
    #[serde(default)]
    pub environment: EnvironmentConfig,
    #[serde(default)]
    pub incremental: bool,
    #[serde(default)]
    pub spawn_thread: bool,
    #[serde(flatten)]
    pub other: HashMap<String, toml::Value>,
}

#[derive(Debug, Deserialize)]
struct ExecutorConfigFile {
    executors: HashMap<String, ExecutorConfig>,
    #[serde(default)]
    cache: Option<CacheTomlConfig>,
}

#[derive(Debug, Deserialize)]
struct CacheTomlConfig {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    db_path: Option<String>,
}

pub fn load_executors_from_toml(path: &std::path::Path) -> Result<(ExecutorRegistry, HashMap<String, Vec<ExecutorTaskConfig>>, Option<aunic::CacheConfig>), String> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read config: {}", e))?;

    let config: ExecutorConfigFile = toml::from_str(&content)
        .map_err(|e| format!("Failed to parse config: {}", e))?;

    let cache_config = config.cache.as_ref().and_then(|c| {
        if c.enabled {
            Some(aunic::CacheConfig {
                enabled: true,
                db_path: c.db_path.clone(),
            })
        } else {
            None
        }
    });

    let config_dir = path.parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_string());

    let mut registry = ExecutorRegistry::new();
    let mut task_configs: HashMap<String, Vec<ExecutorTaskConfig>> = HashMap::new();

    for (_, exec_config) in config.executors {
        let mut env_config = exec_config.environment.clone();
        if env_config.working_directory.is_empty() {
            env_config.working_directory = config_dir.clone();
        }
        let mut executor: Box<dyn Executor> = match exec_config.executor_type.as_str() {
            "java" => Box::new(JavaExecutor::new(&exec_config.name, &exec_config.version)),
            "cpp" | "c_cpp" => Box::new(CppExecutor::new(&exec_config.name, &exec_config.version)),
            "jni_linker" => {
                let java_from = exec_config.inputs.get("methods")
                    .and_then(|d| d.from.clone())
                    .unwrap_or_default();
                let cpp_from = exec_config.inputs.get("functions")
                    .and_then(|d| d.from.clone())
                    .unwrap_or_default();
                Box::new(
                    JniLinkerExecutor::new(&exec_config.name, &exec_config.version)
                        .with_java_executor(&java_from)
                        .with_cpp_executor(&cpp_from),
                )
            }
            "graph_search" => Box::new(GraphSearchExecutor::new(&exec_config.name, &exec_config.version)),
            "cfg" => Box::new(CfgExecutor::new(&exec_config.name, &exec_config.version)),
            "cfg_path_search" => {
                let timeout_ms = exec_config.other.get("timeout_ms")
                    .and_then(|v| v.as_integer())
                    .unwrap_or(5000) as u64;
                let max_paths = exec_config.other.get("max_paths")
                    .and_then(|v| v.as_integer())
                    .unwrap_or(100) as usize;
                let max_depth = exec_config.other.get("max_depth")
                    .and_then(|v| v.as_integer())
                    .unwrap_or(64) as usize;
                Box::new(
                    CfgPathExecutor::new(&exec_config.name, &exec_config.version)
                        .with_timeout(timeout_ms)
                        .with_max_paths(max_paths)
                        .with_max_depth(max_depth),
                )
            }
            "cfg_feasibility" => {
                let timeout_ms = exec_config.other.get("timeout_ms")
                    .and_then(|v| v.as_integer())
                    .unwrap_or(10000) as u64;
                let max_paths = exec_config.other.get("max_paths")
                    .and_then(|v| v.as_integer())
                    .unwrap_or(50) as usize;
                Box::new(
                    CfgFeasibilityExecutor::new(&exec_config.name, &exec_config.version)
                        .with_timeout(timeout_ms)
                        .with_max_paths(max_paths),
                )
            }
            "pointsto" => {
                Box::new(PointsToExecutor::new(&exec_config.name, &exec_config.version))
            }
            "external" => {
                let executable = exec_config.other.get("executable")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let args = exec_config.other.get("args")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let output_format = exec_config.other.get("output_format")
                    .and_then(|v| v.as_str())
                    .map(|s| match s {
                        "graph_fragments" => external_tool_executor::OutputFormat::GraphFragments,
                        _ => external_tool_executor::OutputFormat::Raw,
                    })
                    .unwrap_or(external_tool_executor::OutputFormat::Raw);
                let grpc_mode = exec_config.other.get("grpc_mode")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                Box::new(
                    ExternalToolExecutor::new(&exec_config.name, &exec_config.version)
                        .with_executable(&executable)
                        .with_args(args)
                        .with_environment(env_config.clone())
                        .with_output_format(output_format)
                        .with_grpc_mode(grpc_mode),
                )
            }
            _ => return Err(format!("Unknown executor type: '{}'", exec_config.executor_type)),
        };

        executor.set_environment(env_config);
        executor.set_incremental(exec_config.incremental);
        executor.set_spawn_thread(exec_config.spawn_thread);
        executor.set_inputs(exec_config.inputs.into_values().collect());
        executor.set_outputs(exec_config.outputs.into_values().collect());

        if !exec_config.tasks.is_empty() {
            task_configs.insert(exec_config.name.clone(), exec_config.tasks.clone());
        }

        registry.register(executor);
    }

    Ok((registry, task_configs, cache_config))
}
