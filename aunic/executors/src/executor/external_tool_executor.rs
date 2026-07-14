use std::collections::HashMap;

use aunic::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance, EnvironmentConfig,
};
use aunic::orchestrator::{FragmentNode, FragmentEdge};

#[derive(Debug, Clone, PartialEq)]
pub enum OutputFormat {
    Raw,
    GraphFragments,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct WorkerGraphOutput {
    nodes: Vec<WorkerNode>,
    edges: Vec<WorkerEdge>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct WorkerNode {
    id: i64,
    #[serde(rename = "type")]
    node_type: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    return_type: Option<String>,
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    source_file: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    function: Option<String>,
    #[serde(default)]
    entry_bb: Option<i64>,
    #[serde(default)]
    start_line: Option<u32>,
    #[serde(default)]
    start_column: Option<u32>,
    #[serde(default)]
    end_line: Option<u32>,
    #[serde(default)]
    end_column: Option<u32>,
    #[serde(default)]
    annotations: Option<serde_json::Value>,
    #[serde(default)]
    is_native: Option<bool>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct WorkerEdge {
    from: i64,
    to: i64,
    relation: String,
    confidence: String,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    condition: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolVersionInfo {
    pub worker_version: Option<String>,
    pub libclang_version: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, String>,
}

impl ToolVersionInfo {
    fn fingerprint(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref v) = self.worker_version {
            parts.push(format!("worker={}", v));
        }
        if let Some(ref v) = self.libclang_version {
            parts.push(format!("libclang={}", v));
        }
        let mut extras: Vec<_> = self.extra.iter().collect();
        extras.sort_by_key(|(k, _)| *k);
        for (k, v) in extras {
            parts.push(format!("{}={}", k, v));
        }
        parts.join(",")
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CacheFingerprint {
    source_hash: String,
    tool_version_fingerprint: String,
    args_hash: String,
    env_hash: String,
}

impl CacheFingerprint {
    fn compute(
        source_path: &str,
        tool_version: &Option<ToolVersionInfo>,
        args: &[String],
        env_fingerprint: &str,
    ) -> Self {
        use std::hash::{Hash, Hasher};
        let source_hash = file_content_hash(source_path)
            .unwrap_or_else(|| format!("missing:{}", source_path));

        let tool_version_fingerprint = tool_version
            .as_ref()
            .map(|v| v.fingerprint())
            .unwrap_or_default();

        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for arg in args {
            arg.hash(&mut hasher);
        }
        let args_hash = format!("{:016x}", hasher.finish());

        Self {
            source_hash,
            tool_version_fingerprint,
            args_hash,
            env_hash: env_fingerprint.to_string(),
        }
    }

    fn to_key(&self) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.source_hash.hash(&mut hasher);
        self.tool_version_fingerprint.hash(&mut hasher);
        self.args_hash.hash(&mut hasher);
        self.env_hash.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }
}

fn file_content_hash(path: &str) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let content = std::fs::read(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    Some(format!("{:016x}", hasher.finish()))
}

pub struct ExternalToolExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    executable: String,
    args: Vec<String>,
    environment: EnvironmentConfig,
    output_format: OutputFormat,
    grpc_mode: bool,
    grpc_port: u16,
    tool_version: Option<ToolVersionInfo>,
    cache: HashMap<String, String>,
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
            incremental: false,
            spawn_thread: false,
            environment: EnvironmentConfig::default(),
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
            executable: String::new(),
            args: Vec::new(),
            environment: EnvironmentConfig::default(),
            output_format: OutputFormat::Raw,
            grpc_mode: false,
            grpc_port: 0,
            tool_version: None,
            cache: HashMap::new(),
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

    pub fn with_environment(mut self, env: EnvironmentConfig) -> Self {
        self.environment = env;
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

    pub fn with_output_format(mut self, format: OutputFormat) -> Self {
        self.output_format = format;
        self
    }

    pub fn with_grpc_mode(mut self, grpc_mode: bool) -> Self {
        self.grpc_mode = grpc_mode;
        self
    }

    pub fn set_grpc_port(&mut self, port: u16) {
        self.grpc_port = port;
    }

    fn probe_tool_version(executable: &str) -> Option<ToolVersionInfo> {
        let output = std::process::Command::new(executable)
            .arg("--version")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(stdout.trim()).ok()
    }

    fn parse_graph_fragments(json_str: &str, trace_id: &str) -> Result<(Vec<FragmentNode>, Vec<FragmentEdge>), String> {
        let output: WorkerGraphOutput = serde_json::from_str(json_str)
            .map_err(|e| format!("Failed to parse graph JSON: {}", e))?;

        let mut nodes = Vec::new();
        let mut edges = Vec::new();

        for wn in &output.nodes {
            let mut attrs = HashMap::new();
            attrs.insert("tool".to_string(), "external".to_string());
            if let Some(ref name) = wn.name {
                attrs.insert("name".to_string(), name.clone());
            }
            if let Some(ref rt) = wn.return_type {
                attrs.insert("return_type".to_string(), rt.clone());
            }
            if let Some(ref cls) = wn.class {
                attrs.insert("class".to_string(), cls.clone());
            }
            if let Some(ref sf) = wn.source_file {
                attrs.insert("source_file".to_string(), sf.clone());
            }
            if let Some(ref kind) = wn.kind {
                attrs.insert("kind".to_string(), kind.clone());
            }
            if let Some(ref text) = wn.text {
                attrs.insert("text".to_string(), text.clone());
            }
            if let Some(ref label) = wn.label {
                attrs.insert("label".to_string(), label.clone());
            }
            if let Some(ref func) = wn.function {
                attrs.insert("function".to_string(), func.clone());
            }
            if let Some(entry_bb) = wn.entry_bb {
                attrs.insert("entry_bb".to_string(), entry_bb.to_string());
            }
            if let Some(sl) = wn.start_line {
                attrs.insert("start_line".to_string(), sl.to_string());
            }
            if let Some(sc) = wn.start_column {
                attrs.insert("start_column".to_string(), sc.to_string());
            }
            if let Some(el) = wn.end_line {
                attrs.insert("end_line".to_string(), el.to_string());
            }
            if let Some(ec) = wn.end_column {
                attrs.insert("end_column".to_string(), ec.to_string());
            }
            if let Some(ref annotations) = wn.annotations {
                attrs.insert("annotations".to_string(), annotations.to_string());
            }
            if let Some(is_native) = wn.is_native {
                if is_native {
                    attrs.insert("is_native".to_string(), "true".to_string());
                }
            }

            nodes.push(FragmentNode {
                id: wn.id,
                node_type: wn.node_type.clone(),
                attributes: attrs,
            });
        }

        for we in &output.edges {
            let mut attrs = HashMap::new();
            attrs.insert("tool".to_string(), "external".to_string());
            attrs.insert("trace_id".to_string(), trace_id.to_string());
            if let Some(ref branch) = we.branch {
                attrs.insert("branch".to_string(), branch.clone());
            }
            if let Some(ref condition) = we.condition {
                attrs.insert("condition".to_string(), condition.clone());
            }

            edges.push(FragmentEdge {
                from: we.from,
                to: we.to,
                relation: we.relation.clone(),
                confidence: we.confidence.clone(),
                attributes: attrs,
            });
        }

        Ok((nodes, edges))
    }
}

impl Executor for ExternalToolExecutor {
    fn descriptor(&self) -> &ExecutorDescriptor {
        &self.descriptor
    }

    fn state(&self) -> &ExecutorState {
        &self.state
    }

    fn check(&mut self, context: &TaskContext) -> CheckResult {
        self.state = ExecutorState::CheckingCache;

        if self.output_format == OutputFormat::GraphFragments && !context.task_config.source.is_empty() {
            let executable = context.resolved_environment.expand(&self.executable);
            if self.tool_version.is_none() {
                self.tool_version = Self::probe_tool_version(&executable);
            }

            let env_fp = self.environment.fingerprint();
            let fp = CacheFingerprint::compute(
                &context.task_config.source,
                &self.tool_version,
                &self.args,
                &env_fp,
            );
            let key = fp.to_key();

            if let Some(cached_key) = self.cache.get(&context.task_id) {
                if *cached_key == key {
                    self.state = ExecutorState::Ready;
                    return CheckResult::CacheHit;
                }
            }
        }

        self.state = ExecutorState::Ready;
        CheckResult::CacheMiss
    }

    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String> {
        let _timer = aunic::perf::ScopeTimer::new(format!(
            "external_execute({})", context.task_config.name
        ));
        self.state = ExecutorState::Running;

        if self.executable.is_empty() {
            self.state = ExecutorState::Failed("No executable configured".to_string());
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                "ExternalToolExecutor has no executable configured",
            ));
        }

        let executable = context.resolved_environment.expand(&self.executable);

        if self.tool_version.is_none() && self.output_format == OutputFormat::GraphFragments {
            self.tool_version = Self::probe_tool_version(&executable);
        }

        let mut command = std::process::Command::new(&executable);
        for arg in &self.args {
            let expanded = context.resolved_environment.expand(arg);
            command.arg(expanded);
        }
        command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());

        context.resolved_environment.apply_to_command(&mut command);

        let expanded_source = if !context.task_config.source.is_empty() {
            let resolved = context.resolved_environment.resolve_source_path(&context.task_config.source);
            command.arg(&resolved);
            resolved
        } else {
            String::new()
        };

        for (key, value) in &context.task_config.params {
            command.arg(format!("--{}={}", key, value));
        }

        // In gRPC mode, pass the gRPC port to the external tool
        if self.grpc_mode && self.grpc_port > 0 {
            command.arg(format!("--grpc-port={}", self.grpc_port));
        }

        // Debug: log the full command line
        let cmd_args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        log::info!(target: "aunic::executor", "[{}] Full command: {} {:?}", context.task_config.name, self.executable, cmd_args);

        let command_str = format!("{} {}", self.executable, self.args.join(" "));

        // In gRPC mode, the external tool sends fragments via gRPC instead of stdout.
        // We still wait for the process to exit, but skip stdout parsing.
        if self.grpc_mode && self.grpc_port > 0 {
            match command.output() {
                Ok(output) => {
                    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                    if !stderr.is_empty() {
                        log::info!(target: "aunic::executor", "[{}] stderr: {}", context.task_config.name, stderr);
                    }

                    if !output.status.success() {
                        log::warn!(target: "aunic::executor", "[{}] process failed: {}", context.task_config.name, stderr);
                        self.state = ExecutorState::Failed(stderr.clone());
                        return Ok(ExecutorOutput::failure(&context.task_config.name, &stderr));
                    }

                    // Fragments were merged by the Orchestrator via gRPC.
                    // We don't know exact counts here, so report 0/0 — the blackboard
                    // already has the data from the gRPC fragment path.
                    let mut prov = build_provenance(
                        &self.descriptor.name,
                        &self.descriptor.version,
                        &self.descriptor.executor_type,
                        &command_str,
                        Some(std::path::Path::new(&expanded_source)),
                        &context.dependency_provenances,
                    );

                    if let Some(ref tv) = self.tool_version {
                        prov = prov.with_tool_dependencies(
                            serde_json::to_string(tv).unwrap_or_default()
                        );
                    }

                    self.state = ExecutorState::Completed;
                    Ok(ExecutorOutput::success(&context.task_config.name, 0, 0)
                        .with_provenance(prov))
                }
                Err(e) => {
                    self.state = ExecutorState::Failed(format!("{}", e));
                    Ok(ExecutorOutput::failure(
                        &context.task_config.name,
                        &format!("Failed to spawn external tool: {}", e),
                    ))
                }
            }
        } else {
            match command.output() {
                Ok(output) => {
                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                        self.state = ExecutorState::Failed(stderr.clone());
                        return Ok(ExecutorOutput::failure(&context.task_config.name, &stderr));
                    }

                    let stdout = String::from_utf8_lossy(&output.stdout).to_string();

                    if self.output_format == OutputFormat::GraphFragments {
                        match Self::parse_graph_fragments(&stdout, &context.task_id) {
                            Ok((nodes, edges)) => {
                                let merge_strategy = if context.task_config.merge_strategy.is_empty() {
                                    None
                                } else {
                                    Some(context.task_config.merge_strategy.as_str())
                                };
                                let (nodes_added, edges_added) = context.blackboard.merge_fragment(
                                    &context.task_id,
                                    nodes,
                                    edges,
                                    merge_strategy,
                                );

                                if !context.task_config.source.is_empty() {
                                    let env_fp = self.environment.fingerprint();
                                    let fp = CacheFingerprint::compute(
                                        &context.task_config.source,
                                        &self.tool_version,
                                        &self.args,
                                        &env_fp,
                                    );
                                    self.cache.insert(context.task_id.clone(), fp.to_key());
                                }

                                let mut prov = build_provenance(
                                    &self.descriptor.name,
                                    &self.descriptor.version,
                                    &self.descriptor.executor_type,
                                    &command_str,
                                    Some(std::path::Path::new(&expanded_source)),
                                    &context.dependency_provenances,
                                );

                                if let Some(ref tv) = self.tool_version {
                                    prov = prov.with_tool_dependencies(
                                        serde_json::to_string(tv).unwrap_or_default()
                                    );
                                }

                                self.state = ExecutorState::Completed;
                                Ok(ExecutorOutput::success(&context.task_config.name, nodes_added, edges_added)
                                    .with_provenance(prov))
                            }
                            Err(e) => {
                                self.state = ExecutorState::Failed(e.clone());
                                Ok(ExecutorOutput::failure(&context.task_config.name, &e))
                            }
                        }
                    } else {
                        let mut artifacts = HashMap::new();
                        artifacts.insert("stdout".to_string(), stdout);

                        let mut prov = build_provenance(
                            &self.descriptor.name,
                            &self.descriptor.version,
                            &self.descriptor.executor_type,
                            &command_str,
                            None,
                            &context.dependency_provenances,
                        );
                        if let Some(code) = output.status.code() {
                            prov = prov.with_toolchain_version(&code.to_string());
                        }

                        self.state = ExecutorState::Completed;
                        Ok(ExecutorOutput {
                            task_name: context.task_config.name.clone(),
                            success: true,
                            nodes_added: 0,
                            edges_added: 0,
                            error: None,
                            artifacts,
                            provenance: Some(prov),
                        })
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
    }

    fn reset(&mut self) {
        self.state = ExecutorState::Ready;
        self.cache.clear();
        self.tool_version = None;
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

    fn set_grpc_port(&mut self, port: u16) {
        self.grpc_port = port;
    }
}
