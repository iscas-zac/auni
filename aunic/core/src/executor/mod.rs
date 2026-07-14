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
            let (var_name, _end_offset, brace) = if rest.starts_with('{') {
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
        full.to_string_lossy().to_string()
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
    #[serde(default)]
    pub merge_strategy: String,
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

    fn set_grpc_port(&mut self, _port: u16) {}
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

    pub fn set_grpc_port_all(&mut self, port: u16) {
        for executor in self.executors.values_mut() {
            executor.set_grpc_port(port);
        }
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
    // Track output hashes per executor for content-addressable downstream caching
    // Each executor may have multiple tasks, so we collect a Vec of hashes per executor
    let mut output_hash_map: HashMap<String, Vec<String>> = HashMap::new();

    // ── Detect circular dynamic dependencies ──
    // Collect all tasks with their dynamically_enables declarations
    let dynamic_dep_info: Vec<(String, String, Vec<(String, String)>)> = {
        let mut info = Vec::new();
        for (exec_name, tasks) in &task_configs {
            if tasks.is_empty() {
                info.push((exec_name.clone(), format!("{}-default", exec_name), Vec::new()));
            } else {
                for tc in tasks {
                    let enables = tc.params.get("dynamically_enables")
                        .map(|s| {
                            s.split(',')
                                .map(|p| {
                                    let parts: Vec<&str> = p.trim().splitn(2, ':').collect();
                                    if parts.len() == 2 {
                                        (parts[0].to_string(), parts[1].to_string())
                                    } else {
                                        (p.trim().to_string(), String::new())
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    info.push((exec_name.clone(), tc.name.clone(), enables));
                }
            }
        }
        info
    };
    let circular_tasks = crate::cache::detect_circular_dynamic_deps(&dynamic_dep_info);

    // Helper: check task-level cache and load results if hit.
    // Returns Some((ExecutorOutput, output_hash)) if cache hit, None if cache miss.
    let check_and_load_task_cache = |
        input: &crate::cache::TaskInput,
        config: &crate::cache::TaskConfig,
        blackboard: &Arc<GlobalBlackboard>,
    | -> Option<(ExecutorOutput, String)> {
        let cache = blackboard.cache()?;
        if let Some(record) = cache.check_task_cache(input, config) {
            let (nodes_added, edges_added) = cache.load_task_results(&record, blackboard);
            log::info!(target: "aunic::executor",
                "[{}] Task cache hit: loaded {} nodes, {} edges from cache",
                config.task_name, nodes_added, edges_added);
            let output = ExecutorOutput::success(&config.task_name, nodes_added, edges_added)
                .with_provenance(serde_json::from_str(&record.provenance_json)
                    .unwrap_or_else(|_| Provenance::new(&config.executor_name, "", "cache")));
            Some((output, record.output_hash))
        } else {
            None
        }
    };

    // Helper: record task results to cache after execution.
    // Returns the output hash for content-addressable downstream caching.
    let record_task_output = |
        input: &crate::cache::TaskInput,
        config: &crate::cache::TaskConfig,
        provenance: &Provenance,
        blackboard: &Arc<GlobalBlackboard>,
    | -> Option<String> {
        let cache = match blackboard.cache() {
            Some(c) => c,
            None => return None,
        };

        // Collect node names and edge descriptors produced by this task
        let graph = blackboard.graph();
        let mut node_names = Vec::new();
        let mut edge_descriptors = Vec::new();

        for node in graph.all_nodes() {
            node_names.push(node.name.clone());
        }
        for (_eid, edge) in graph.all_edges_with_ids() {
            let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
            let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
            edge_descriptors.push(format!("{}|{}|{}", from_name, to_name, edge.relation.as_str()));
        }

        let output_hash = crate::cache::compute_output_hash(&node_names, &edge_descriptors);

        if let Err(e) = cache.record_task_result(input, config, provenance, node_names, edge_descriptors) {
            log::warn!(target: "aunic::cache", "Failed to record task result: {}", e);
        }

        Some(output_hash)
    };

    for level in dag.execution_order() {
        let mut spawned: Vec<std::thread::JoinHandle<Result<(String, Box<dyn Executor>, ExecutorOutput, Option<String>), String>>> = Vec::new();

        for executor_name in level {
            let executor = registry.get_mut(executor_name)
                .ok_or_else(|| format!("Executor '{}' not found in registry", executor_name))?;

            let dep_names = dag.dependencies_of(executor_name);
            let dependency_provenances: Vec<Provenance> = dep_names
                .iter()
                .filter_map(|n| provenance_map.get(n).cloned())
                .collect();

            // Build upstream refs from dependency output hashes
            // Combine all task output hashes from each dependency executor into one UpstreamRef
            let upstream_refs: Vec<crate::cache::UpstreamRef> = dep_names
                .iter()
                .filter_map(|dep_name| {
                    let hashes = output_hash_map.get(dep_name)?;
                    // Combine all task output hashes for this executor
                    let combined = crate::cache::compute_output_hash(
                        &hashes.clone(),
                        &[],
                    );
                    // Find a representative task_name for this dependency executor
                    let dep_task_name = task_configs.get(dep_name)
                        .and_then(|tasks| tasks.first())
                        .map(|t| t.name.clone())
                        .unwrap_or_else(|| format!("{}-default", dep_name));
                    Some(crate::cache::UpstreamRef {
                        executor_name: dep_name.clone(),
                        task_name: dep_task_name,
                        output_hash: combined,
                    })
                })
                .collect();

            let incremental = executor.descriptor().incremental;
            let spawn_thread = executor.descriptor().spawn_thread;
            let executor_env = executor.descriptor().environment.clone();
            let tool_type = executor.descriptor().executor_type.clone();

            let tasks = task_configs.get(executor_name)
                .cloned()
                .unwrap_or_default();

            if tasks.is_empty() {
                let resolved = executor_env.overlay(&EnvironmentConfig::default()).resolve();
                let task_id = format!("{}-default", executor_name);
                let task_config = ExecutorTaskConfig {
                    name: task_id.clone(),
                    source: String::new(),
                    language: String::new(),
                    params: HashMap::new(),
                    environment: EnvironmentConfig::default(),
                    merge_strategy: String::new(),
                };
                let context = TaskContext {
                    task_id: task_id.clone(),
                    blackboard: blackboard.clone(),
                    task_config: task_config.clone(),
                    dependency_provenances: dependency_provenances.clone(),
                    incremental,
                    resolved_environment: resolved,
                };

                let task_input = crate::cache::TaskInput::from_source(&task_config.source)
                    .with_upstream(upstream_refs.clone());
                let task_cfg = crate::cache::TaskConfig::from_parts(
                    executor_name, &task_id, &tool_type,
                    &task_config.language, &task_config.params,
                );

                // Check if this task is in a circular dynamic dependency → skip incremental
                let is_circular = circular_tasks.contains(&(executor_name.to_string(), task_config.name.clone()));
                let can_incremental = incremental && !task_cfg.interactive && !is_circular;

                // Task-level cache check
                if can_incremental {
                    if let Some((cached_output, out_hash)) = check_and_load_task_cache(
                        &task_input, &task_cfg, &blackboard,
                    ) {
                        if let Some(ref prov) = cached_output.provenance {
                            provenance_map.insert(executor_name.clone(), prov.clone());
                        }
                        if !out_hash.is_empty() {
                            output_hash_map.entry(executor_name.clone()).or_default().push(out_hash);
                        }
                        all_outputs.push(cached_output);
                        continue;
                    }
                }

                if spawn_thread {
                    let name = executor_name.clone();
                    let task_input_clone = task_input.clone();
                    let task_cfg_clone = task_cfg.clone();
                    let boxed = registry.remove(&name)
                        .ok_or_else(|| format!("Failed to remove executor '{}' for spawning", name))?;
                    let bb = blackboard.clone();
                    spawned.push(std::thread::spawn(move || {
                        let mut exec = boxed;
                        let output = exec.execute(context)?;
                        // Record task result to cache
                        let out_hash = if output.success {
                            if let Some(ref prov) = output.provenance {
                                record_task_output(
                                    &task_input_clone, &task_cfg_clone,
                                    prov, &bb,
                                )
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        Ok((name, exec, output, out_hash))
                    }));
                } else {
                    let output = executor.execute(context)?;
                    if let Some(ref prov) = output.provenance {
                        provenance_map.insert(executor_name.clone(), prov.clone());
                        if output.success {
                            if let Some(out_hash) = record_task_output(
                                &task_input, &task_cfg,
                                prov, &blackboard,
                            ) {
                                output_hash_map.entry(executor_name.to_string()).or_default().push(out_hash);
                            }
                        }
                    }
                    all_outputs.push(output);
                }
            } else {
                for task_config in tasks {
                    let resolved = executor_env.overlay(&task_config.environment).resolve();
                    let task_id = format!("{}-{}", executor_name, task_config.name);
                    let context = TaskContext {
                        task_id: task_id.clone(),
                        blackboard: blackboard.clone(),
                        task_config: task_config.clone(),
                        dependency_provenances: dependency_provenances.clone(),
                        incremental,
                        resolved_environment: resolved,
                    };

                    let task_input = crate::cache::TaskInput::from_source(&task_config.source)
                        .with_upstream(upstream_refs.clone());
                    let task_cfg = crate::cache::TaskConfig::from_parts(
                        executor_name, &task_id, &tool_type,
                        &task_config.language, &task_config.params,
                    );

                    // Check if this task is in a circular dynamic dependency → skip incremental
                    let is_circular = circular_tasks.contains(&(executor_name.to_string(), task_config.name.clone()));
                    let can_incremental = incremental && !task_cfg.interactive && !is_circular;

                    // Task-level cache check
                    if can_incremental {
                        if let Some((cached_output, out_hash)) = check_and_load_task_cache(
                            &task_input, &task_cfg, &blackboard,
                        ) {
                            if let Some(ref prov) = cached_output.provenance {
                                provenance_map.insert(executor_name.clone(), prov.clone());
                            }
                            if !out_hash.is_empty() {
                                output_hash_map.entry(executor_name.to_string()).or_default().push(out_hash);
                            }
                            all_outputs.push(cached_output);
                            continue;
                        }
                    }

                    if spawn_thread {
                        let name = executor_name.clone();
                        let task_input_clone = task_input.clone();
                        let task_cfg_clone = task_cfg.clone();
                        let boxed = registry.remove(&name)
                            .ok_or_else(|| format!("Failed to remove executor '{}' for spawning", name))?;
                        let bb = blackboard.clone();
                        spawned.push(std::thread::spawn(move || {
                            let mut exec = boxed;
                            let output = exec.execute(context)?;
                            // Record task result to cache
                            let out_hash = if output.success {
                                if let Some(ref prov) = output.provenance {
                                    record_task_output(
                                        &task_input_clone, &task_cfg_clone,
                                        prov, &bb,
                                    )
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            Ok((name, exec, output, out_hash))
                        }));
                    } else {
                        let executor = registry.get_mut(executor_name).unwrap();
                        let output = executor.execute(context)?;
                        if let Some(ref prov) = output.provenance {
                            provenance_map.insert(executor_name.clone(), prov.clone());
                            if output.success {
                                if let Some(out_hash) = record_task_output(
                                    &task_input, &task_cfg,
                                    prov, &blackboard,
                                ) {
                                    output_hash_map.entry(executor_name.to_string()).or_default().push(out_hash);
                                }
                            }
                        }
                        all_outputs.push(output);
                    }
                }
            }
        }

        for handle in spawned {
            match handle.join() {
                Ok(Ok((name, exec, output, out_hash))) => {
                    if let Some(ref prov) = output.provenance {
                        provenance_map.insert(name.clone(), prov.clone());
                    }
                    if let Some(hash) = out_hash {
                        if !hash.is_empty() {
                            output_hash_map.entry(name.clone()).or_default().push(hash);
                        }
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

    // Persist graph to cache if caching is enabled
    if let Err(e) = blackboard.persist_to_cache() {
        log::warn!(target: "aunic::cache", "Failed to persist graph to cache: {}", e);
    }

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
