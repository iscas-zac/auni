pub mod java_executor;
pub mod cpp_executor;
pub mod jni_linker_executor;
pub mod graph_search_executor;
pub mod external_tool_executor;

pub use java_executor::JavaExecutor;
pub use cpp_executor::CppExecutor;
pub use jni_linker_executor::JniLinkerExecutor;
pub use graph_search_executor::GraphSearchExecutor;
pub use external_tool_executor::ExternalToolExecutor;

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graph::Provenance;
use crate::orchestrator::GlobalBlackboard;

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

            let tasks = task_configs.get(executor_name)
                .cloned()
                .unwrap_or_default();

            if tasks.is_empty() {
                let context = TaskContext {
                    task_id: format!("{}-default", executor_name),
                    blackboard: blackboard.clone(),
                    task_config: ExecutorTaskConfig {
                        name: format!("{}-default", executor_name),
                        source: String::new(),
                        language: String::new(),
                        params: HashMap::new(),
                    },
                    dependency_provenances: dependency_provenances.clone(),
                    incremental,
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
                    let context = TaskContext {
                        task_id: format!("{}-{}", executor_name, task_config.name),
                        blackboard: blackboard.clone(),
                        task_config,
                        dependency_provenances: dependency_provenances.clone(),
                        incremental,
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
    pub working_directory: String,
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
                        .with_working_directory(&exec_config.working_directory)
                        .with_output_format(output_format),
                )
            }
            _ => return Err(format!("Unknown executor type: '{}'", exec_config.executor_type)),
        };

        executor.set_incremental(exec_config.incremental);
        executor.set_spawn_thread(exec_config.spawn_thread);

        if !exec_config.tasks.is_empty() {
            task_configs.insert(exec_config.name.clone(), exec_config.tasks.clone());
        }

        registry.register(executor);
    }

    Ok((registry, task_configs))
}
