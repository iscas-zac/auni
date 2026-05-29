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

pub use java_executor::JavaExecutor;
pub use cpp_executor::CppExecutor;
pub use jni_linker_executor::JniLinkerExecutor;
pub use graph_search_executor::GraphSearchExecutor;
pub use external_tool_executor::ExternalToolExecutor;
pub use cfg_executor::CfgExecutor;
pub use cfg_path_executor::CfgPathExecutor;
pub use cfg_feasibility::CfgFeasibilityExecutor;

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graph::Provenance;
use crate::orchestrator::GlobalBlackboard;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EnvironmentConfig {
    #[serde(default)]
    pub working_directory: String,
    #[serde(default)]
    pub env_vars: HashMap<String, String>,
    #[serde(default)]
    pub env_inherit: Vec<String>,
}

impl EnvironmentConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_working_directory(mut self, wd: impl Into<String>) -> Self {
        self.working_directory = wd.into();
        self
    }

    pub fn with_env_var(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env_vars.insert(key.into(), value.into());
        self
    }

    pub fn with_env_inherit(mut self, var: impl Into<String>) -> Self {
        self.env_inherit.push(var.into());
        self
    }

    pub fn resolve(&self) -> ResolvedEnvironment {
        let mut env: HashMap<String, String> = HashMap::new();

        for var_name in &self.env_inherit {
            if let Ok(val) = std::env::var(var_name) {
                env.insert(var_name.clone(), val);
            }
        }

        for (key, value) in &self.env_vars {
            let expanded_value = Self::expand_string(value, &env);
            env.insert(key.clone(), expanded_value);
        }

        let wd = if self.working_directory.is_empty() {
            std::env::current_dir().unwrap_or_default().to_string_lossy().to_string()
        } else {
            Self::expand_string(&self.working_directory, &env)
        };

        ResolvedEnvironment {
            working_directory: wd,
            env,
        }
    }

    pub fn overlay(&self, task_env: &EnvironmentConfig) -> EnvironmentConfig {
        let mut merged = self.clone();

        if !task_env.working_directory.is_empty() {
            merged.working_directory = task_env.working_directory.clone();
        }

        for (key, value) in &task_env.env_vars {
            merged.env_vars.insert(key.clone(), value.clone());
        }

        for var in &task_env.env_inherit {
            if !merged.env_inherit.contains(var) {
                merged.env_inherit.push(var.clone());
            }
        }

        merged
    }

    fn expand_string(s: &str, env: &HashMap<String, String>) -> String {
        let mut result = s.to_string();
        for (key, value) in env {
            result = result.replace(&format!("${}", key), value);
            result = result.replace(&format!("${{{}}}", key), value);
        }
        let mut start = 0;
        while let Some(dollar_pos) = result[start..].find('$') {
            let abs_pos = start + dollar_pos;
            if abs_pos + 1 >= result.len() {
                break;
            }
            let rest = &result[abs_pos + 1..];
            let (var_name, end_offset, brace) = if rest.starts_with('{') {
                if let Some(close) = rest.find('}') {
                    (&rest[1..close], close + 1, true)
                } else {
                    break;
                }
            } else {
                let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
                if end == 0 {
                    start = abs_pos + 1;
                    continue;
                }
                (&rest[..end], end, false)
            };
            if !env.contains_key(var_name) {
                if let Ok(val) = std::env::var(var_name) {
                    let pattern = if brace {
                        format!("${{{}}}", var_name)
                    } else {
                        format!("${}", var_name)
                    };
                    result = result.replace(&pattern, &val);
                    start = 0;
                    continue;
                }
            }
            start = abs_pos + 1;
        }
        result
    }

    pub fn fingerprint(&self) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.working_directory.hash(&mut hasher);
        let mut env_sorted: Vec<_> = self.env_vars.iter().collect();
        env_sorted.sort_by_key(|(k, _)| *k);
        for (k, v) in env_sorted {
            k.hash(&mut hasher);
            v.hash(&mut hasher);
        }
        let mut inherit_sorted = self.env_inherit.clone();
        inherit_sorted.sort();
        for v in &inherit_sorted {
            v.hash(&mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedEnvironment {
    pub working_directory: String,
    pub env: HashMap<String, String>,
}

impl ResolvedEnvironment {
    pub fn expand(&self, s: &str) -> String {
        EnvironmentConfig::expand_string(s, &self.env)
    }

    pub fn resolve_source_path(&self, source: &str) -> String {
        if source.is_empty() {
            return source.to_string();
        }
        let expanded = self.expand(source);
        if std::path::Path::new(&expanded).is_absolute() {
            return expanded;
        }
        let full = std::path::Path::new(&self.working_directory).join(&expanded);
        if full.exists() {
            return full.to_string_lossy().to_string();
        }
        expanded
    }

    pub fn apply_to_command(&self, command: &mut std::process::Command) {
        command.current_dir(&self.working_directory);
        for (key, value) in &self.env {
            command.env(key, value);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DataType {
    SourceCode { languages: Vec<String> },
    GraphNodes { node_types: Vec<String> },
    GraphEdges { relations: Vec<String> },
    QueryResult,
    Custom(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataDescriptor {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: DataType,
    #[serde(default)]
    pub from: Option<String>,
}

impl DataDescriptor {
    pub fn new(name: &str, data_type: DataType) -> Self {
        Self {
            name: name.to_string(),
            data_type,
            from: None,
        }
    }

    pub fn from_executor(mut self, executor_name: &str) -> Self {
        self.from = Some(executor_name.to_string());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorDescriptor {
    pub name: String,
    pub version: String,
    #[serde(rename = "type")]
    pub executor_type: String,
    #[serde(default)]
    pub inputs: Vec<DataDescriptor>,
    #[serde(default)]
    pub outputs: Vec<DataDescriptor>,
    #[serde(default)]
    pub environment: EnvironmentConfig,
    #[serde(default)]
    pub incremental: bool,
    #[serde(default)]
    pub spawn_thread: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ExecutorState {
    Uninitialized,
    Ready,
    CheckingCache,
    Running,
    Completed,
    Failed(String),
}

impl ExecutorState {
    pub fn is_terminal(&self) -> bool {
        matches!(self, ExecutorState::Completed | ExecutorState::Failed(_))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum CheckResult {
    CacheHit,
    CacheMiss,
}

pub struct TaskContext {
    pub task_id: String,
    pub blackboard: Arc<GlobalBlackboard>,
    pub task_config: ExecutorTaskConfig,
    pub dependency_provenances: Vec<Provenance>,
    pub incremental: bool,
    pub resolved_environment: ResolvedEnvironment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorTaskConfig {
    pub name: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub params: HashMap<String, String>,
    #[serde(default)]
    pub environment: EnvironmentConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorOutput {
    pub task_name: String,
    pub success: bool,
    pub nodes_added: usize,
    pub edges_added: usize,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub artifacts: HashMap<String, String>,
    #[serde(default)]
    pub provenance: Option<Provenance>,
}

impl ExecutorOutput {
    pub fn success(task_name: &str, nodes: usize, edges: usize) -> Self {
        Self {
            task_name: task_name.to_string(),
            success: true,
            nodes_added: nodes,
            edges_added: edges,
            error: None,
            artifacts: HashMap::new(),
            provenance: None,
        }
    }

    pub fn failure(task_name: &str, error: &str) -> Self {
        Self {
            task_name: task_name.to_string(),
            success: false,
            nodes_added: 0,
            edges_added: 0,
            error: Some(error.to_string()),
            artifacts: HashMap::new(),
            provenance: None,
        }
    }

    pub fn with_provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = Some(provenance);
        self
    }
}

pub trait Executor: Send + Sync {
    fn descriptor(&self) -> &ExecutorDescriptor;

    fn state(&self) -> &ExecutorState;

    fn check(&mut self, _context: &TaskContext) -> CheckResult {
        CheckResult::CacheMiss
    }

    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String>;

    fn reset(&mut self);

    fn set_incremental(&mut self, incremental: bool);

    fn set_spawn_thread(&mut self, spawn_thread: bool);

    fn set_environment(&mut self, env: EnvironmentConfig);

    fn set_inputs(&mut self, inputs: Vec<DataDescriptor>);

    fn set_outputs(&mut self, outputs: Vec<DataDescriptor>);
}

pub struct ExecutorRegistry {
    executors: HashMap<String, Box<dyn Executor>>,
}

impl ExecutorRegistry {
    pub fn new() -> Self {
        Self {
            executors: HashMap::new(),
        }
    }

    pub fn register(&mut self, executor: Box<dyn Executor>) {
        let name = executor.descriptor().name.clone();
        self.executors.insert(name, executor);
    }

    pub fn get(&self, name: &str) -> Option<&dyn Executor> {
        self.executors.get(name).map(|e| e.as_ref())
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Box<dyn Executor>> {
        self.executors.get_mut(name)
    }

    pub fn descriptors(&self) -> Vec<&ExecutorDescriptor> {
        self.executors.values().map(|e| e.descriptor()).collect()
    }

    pub fn names(&self) -> Vec<String> {
        self.executors.keys().cloned().collect()
    }

    pub fn remove(&mut self, name: &str) -> Option<Box<dyn Executor>> {
        self.executors.remove(name)
    }
}

pub struct ExecutionDag {
    nodes: Vec<String>,
    edges: Vec<(String, String)>,
    order: Vec<Vec<String>>,
}

impl ExecutionDag {
    pub fn build(executors: &ExecutorRegistry) -> Result<Self, String> {
        let descriptors: HashMap<&str, &ExecutorDescriptor> = executors
            .executors
            .iter()
            .map(|(name, e)| (name.as_str(), e.descriptor()))
            .collect();

        let mut nodes: Vec<String> = descriptors.keys().map(|k| k.to_string()).collect();
        nodes.sort();

        let mut edges: Vec<(String, String)> = Vec::new();

        for (name, descriptor) in &descriptors {
            for input in &descriptor.inputs {
                if let Some(from) = &input.from {
                    if !descriptors.contains_key(from.as_str()) {
                        return Err(format!(
                            "Executor '{}' requires input '{}' from '{}', but '{}' is not registered",
                            name, input.name, from, from
                        ));
                    }
                    edges.push((from.clone(), name.to_string()));
                }
            }
        }

        let order = Self::topological_sort(&nodes, &edges)?;

        Ok(Self { nodes, edges, order })
    }

    fn topological_sort(
        nodes: &[String],
        edges: &[(String, String)],
    ) -> Result<Vec<Vec<String>>, String> {
        let mut in_degree: HashMap<&str, usize> = HashMap::new();
        let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();

        for node in nodes {
            in_degree.insert(node.as_str(), 0);
            adjacency.insert(node.as_str(), Vec::new());
        }

        for (from, to) in edges {
            adjacency.get_mut(from.as_str()).unwrap().push(to.as_str());
            *in_degree.get_mut(to.as_str()).unwrap() += 1;
        }

        let mut result = Vec::new();
        let mut remaining: Vec<&str> = nodes.iter().map(|s| s.as_str()).collect();

        while !remaining.is_empty() {
            let ready: Vec<&str> = remaining
                .iter()
                .filter(|&&n| in_degree.get(n).copied().unwrap_or(0) == 0)
                .copied()
                .collect();

            if ready.is_empty() {
                return Err(format!(
                    "Cycle detected in executor dependencies: {:?}",
                    remaining
                ));
            }

            for &node in &ready {
                for &neighbor in adjacency.get(node).unwrap_or(&vec![]) {
                    if let Some(deg) = in_degree.get_mut(neighbor) {
                        *deg = deg.saturating_sub(1);
                    }
                }
            }

            result.push(ready.iter().map(|s| s.to_string()).collect());
            let ready_set: std::collections::HashSet<&str> = ready.iter().copied().collect();
            remaining.retain(|n| !ready_set.contains(n));
        }

        Ok(result)
    }

    pub fn execution_order(&self) -> &[Vec<String>] {
        &self.order
    }

    pub fn dependencies_of(&self, name: &str) -> Vec<String> {
        self.edges
            .iter()
            .filter(|(_, to)| to == name)
            .map(|(from, _)| from.clone())
            .collect()
    }

    pub fn dependents_of(&self, name: &str) -> Vec<String> {
        self.edges
            .iter()
            .filter(|(from, _)| from == name)
            .map(|(_, to)| to.clone())
            .collect()
    }
}

pub fn run_dag(
    registry: &mut ExecutorRegistry,
    blackboard: Arc<GlobalBlackboard>,
    task_configs: HashMap<String, Vec<ExecutorTaskConfig>>,
) -> Result<Vec<ExecutorOutput>, String> {
    let _timer = crate::perf::ScopeTimer::new("run_dag");
    let dag = ExecutionDag::build(registry)?;

    let mut all_outputs = Vec::new();
    let mut provenance_map: HashMap<String, Provenance> = HashMap::new();

    for level in dag.execution_order() {
        let mut spawned: Vec<std::thread::JoinHandle<Result<(String, Box<dyn Executor>, ExecutorOutput), String>>> = Vec::new();

        for executor_name in level {
            let executor = registry.get_mut(executor_name)
                .ok_or_else(|| format!("Executor '{}' not found in registry", executor_name))?;

            let dep_names = dag.dependencies_of(executor_name);
            let dependency_provenances: Vec<Provenance> = dep_names
                .iter()
                .filter_map(|n| provenance_map.get(n).cloned())
                .collect();

            let incremental = executor.descriptor().incremental;
            let spawn_thread = executor.descriptor().spawn_thread;
            let executor_env = executor.descriptor().environment.clone();

            let tasks = task_configs.get(executor_name)
                .cloned()
                .unwrap_or_default();

            if tasks.is_empty() {
                let resolved = executor_env.overlay(&EnvironmentConfig::default()).resolve();
                let context = TaskContext {
                    task_id: format!("{}-default", executor_name),
                    blackboard: blackboard.clone(),
                    task_config: ExecutorTaskConfig {
                        name: format!("{}-default", executor_name),
                        source: String::new(),
                        language: String::new(),
                        params: HashMap::new(),
                        environment: EnvironmentConfig::default(),
                    },
                    dependency_provenances: dependency_provenances.clone(),
                    incremental,
                    resolved_environment: resolved,
                };

                if incremental {
                    match executor.check(&context) {
                        CheckResult::CacheHit => {
                            log::info!(target: "aunic::executor", "[{}] Cache hit, skipping", executor_name);
                            continue;
                        }
                        CheckResult::CacheMiss => {}
                    }
                }

                if spawn_thread {
                    let name = executor_name.clone();
                    let boxed = registry.remove(&name)
                        .ok_or_else(|| format!("Failed to remove executor '{}' for spawning", name))?;
                    spawned.push(std::thread::spawn(move || {
                        let mut exec = boxed;
                        let output = exec.execute(context)?;
                        Ok((name, exec, output))
                    }));
                } else {
                    let output = executor.execute(context)?;
                    if let Some(ref prov) = output.provenance {
                        provenance_map.insert(executor_name.clone(), prov.clone());
                    }
                    all_outputs.push(output);
                }
            } else {
                for task_config in tasks {
                    let resolved = executor_env.overlay(&task_config.environment).resolve();
                    let context = TaskContext {
                        task_id: format!("{}-{}", executor_name, task_config.name),
                        blackboard: blackboard.clone(),
                        task_config,
                        dependency_provenances: dependency_provenances.clone(),
                        incremental,
                        resolved_environment: resolved,
                    };

                    if incremental {
                        let executor = registry.get_mut(executor_name).unwrap();
                        match executor.check(&context) {
                            CheckResult::CacheHit => {
                                log::info!(target: "aunic::executor", "[{}] Cache hit for task '{}', skipping", executor_name, context.task_id);
                                continue;
                            }
                            CheckResult::CacheMiss => {}
                        }
                    }

                    if spawn_thread {
                        let name = executor_name.clone();
                        let boxed = registry.remove(&name)
                            .ok_or_else(|| format!("Failed to remove executor '{}' for spawning", name))?;
                        spawned.push(std::thread::spawn(move || {
                            let mut exec = boxed;
                            let output = exec.execute(context)?;
                            Ok((name, exec, output))
                        }));
                    } else {
                        let executor = registry.get_mut(executor_name).unwrap();
                        let output = executor.execute(context)?;
                        if let Some(ref prov) = output.provenance {
                            provenance_map.insert(executor_name.clone(), prov.clone());
                        }
                        all_outputs.push(output);
                    }
                }
            }
        }

        for handle in spawned {
            match handle.join() {
                Ok(Ok((name, exec, output))) => {
                    if let Some(ref prov) = output.provenance {
                        provenance_map.insert(name.clone(), prov.clone());
                    }
                    all_outputs.push(output);
                    registry.register(exec);
                }
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err("Executor thread panicked".to_string()),
            }
        }
    }

    blackboard.graph().log_stats("after_run_dag");
    crate::perf::log_memory("after_run_dag");
    Ok(all_outputs)
}

pub fn file_hash(path: &std::path::Path) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let content = std::fs::read(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    let hash = hasher.finish();
    Some(format!("{:016x}", hash))
}

pub fn git_commit(dir: &std::path::Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if output.status.success() {
        let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if commit.len() >= 8 {
            Some(commit)
        } else {
            None
        }
    } else {
        None
    }
}

pub fn build_provenance(
    executor_name: &str,
    executor_version: &str,
    executor_type: &str,
    command: &str,
    source_path: Option<&std::path::Path>,
    dependency_provenances: &[Provenance],
) -> Provenance {
    let mut prov = Provenance::new(executor_name, executor_version, executor_type)
        .with_command(command);

    if let Some(path) = source_path {
        if let Some(hash) = file_hash(path) {
            prov = prov.with_source_hash(&path.display().to_string(), &hash);
        }
        if let Some(commit) = git_commit(path.parent().unwrap_or(std::path::Path::new("."))) {
            prov = prov.with_git_commit(&commit);
        }
    }

    for dep_prov in dependency_provenances {
        prov = prov.with_dependency_id(&dep_prov.id);
    }

    prov
}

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
}

pub fn load_executors_from_toml(path: &std::path::Path) -> Result<(ExecutorRegistry, HashMap<String, Vec<ExecutorTaskConfig>>), String> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read config: {}", e))?;

    let config: ExecutorConfigFile = toml::from_str(&content)
        .map_err(|e| format!("Failed to parse config: {}", e))?;

    let mut registry = ExecutorRegistry::new();
    let mut task_configs: HashMap<String, Vec<ExecutorTaskConfig>> = HashMap::new();

    for (_, exec_config) in config.executors {
        let env_config = exec_config.environment.clone();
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
                Box::new(
                    ExternalToolExecutor::new(&exec_config.name, &exec_config.version)
                        .with_executable(&executable)
                        .with_args(args)
                        .with_environment(env_config.clone())
                        .with_output_format(output_format),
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

    Ok((registry, task_configs))
}
