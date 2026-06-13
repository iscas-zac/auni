use aunic::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use aunic::graph::{NodeType, Provenance, Relation, Confidence, NodeId};
use crate::executor::pointsto_verifier;

#[path = "pointsto_helpers.rs"]
pub mod pointsto_helpers;
#[path = "pointsto_rules.rs"]
pub mod pointsto_rules;

pub use pointsto_verifier::PointsToVerificationResult;
use pointsto_rules::{AnalysisContext, Rule, all_rules};
use pointsto_helpers::extract_variable_name;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PointsToEdgeDetail {
    pub rule: String,
    pub source_file: String,
    pub source_line: i32,
    pub variable_name: String,
    pub variable_kind: String,
    pub target_file: String,
    pub target_line: i32,
    pub target_variable_name: String,
    pub target_variable_kind: String,
    pub confidence: String,
}

impl std::fmt::Display for PointsToEdgeDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let source_loc = format_location(&self.source_file, self.source_line);
        let target_loc = format_location(&self.target_file, self.target_line);
        write!(
            f,
            "定义在 {} 的{}「{}」 --flow_to--> 定义在 {} 的{}「{}」 [{}, {}]",
            source_loc,
            self.variable_kind,
            self.variable_name,
            target_loc,
            self.target_variable_kind,
            self.target_variable_name,
            self.rule,
            self.confidence,
        )
    }
}

fn format_location(file: &str, line: i32) -> String {
    if file.is_empty() {
        if line > 0 {
            format!("第{}行", line)
        } else {
            "未知位置".to_string()
        }
    } else {
        let short = file.rsplit('/').next().unwrap_or(file);
        format!("{}:{}", short, line)
    }
}

pub struct FlowEdge {
    pub from: NodeId,
    pub to: NodeId,
    pub confidence: Confidence,
    pub rule: String,
}

pub struct PointsToExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    cache_valid: bool,
}

impl PointsToExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "pointsto".to_string(),
            inputs: vec![
                DataDescriptor::new("methods", DataType::GraphNodes {
                    node_types: vec!["method".to_string(), "function".to_string()],
                }).from_executor("java_analyzer"),
                DataDescriptor::new("instructions", DataType::GraphNodes {
                    node_types: vec!["instruction".to_string(), "basic_block".to_string()],
                }),
                DataDescriptor::new("edges", DataType::GraphEdges {
                    relations: vec!["calls".to_string(), "parameter_to".to_string(), "contains".to_string(), "control_flow".to_string(), "jni_bridge".to_string()],
                }),
            ],
            outputs: vec![
                DataDescriptor::new("flow_edges", DataType::GraphEdges {
                    relations: vec!["flow_to".to_string()],
                }),
            ],
            incremental: false,
            spawn_thread: false,
            environment: aunic::executor::EnvironmentConfig::default(),
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
            cache_valid: false,
        }
    }

    fn run_flow_analysis(graph: &aunic::graph::Graph) -> (Vec<FlowEdge>, Vec<PointsToEdgeDetail>) {
        let mut flow_edges: Vec<FlowEdge> = Vec::new();
        let mut details: Vec<PointsToEdgeDetail> = Vec::new();

        let instr_type = NodeType::new("instruction");
        let method_type = NodeType::new("method");
        let func_type = NodeType::new("function");
        let instructions = graph.find_nodes_by_type(&instr_type);
        let methods = graph.find_nodes_by_type(&method_type);
        let functions = graph.find_nodes_by_type(&func_type);

        log::info!("[pointsto] Found {} instructions, {} methods, {} functions",
            instructions.len(), methods.len(), functions.len());

        let rules = all_rules();
        let mut ctx = AnalysisContext {
            graph,
            flow_edges: &mut flow_edges,
            details: &mut details,
        };

        for rule in &rules {
            log::info!("[pointsto] Applying rule: {}", rule.name());
            rule.apply(&mut ctx);
        }

        for detail in &details {
            log::info!("[pointsto] {}", detail);
        }

        (flow_edges, details)
    }
}

impl Executor for PointsToExecutor {
    fn descriptor(&self) -> &ExecutorDescriptor {
        &self.descriptor
    }

    fn state(&self) -> &ExecutorState {
        &self.state
    }

    fn check(&mut self, _context: &TaskContext) -> CheckResult {
        self.state = ExecutorState::CheckingCache;
        if self.cache_valid {
            self.state = ExecutorState::Ready;
            CheckResult::CacheHit
        } else {
            self.state = ExecutorState::Ready;
            CheckResult::CacheMiss
        }
    }

    fn execute(&mut self, context: TaskContext) -> Result<ExecutorOutput, String> {
        let _timer = aunic::perf::ScopeTimer::new("pointsto_execute");
        self.state = ExecutorState::Running;

        let graph = context.blackboard.graph();

        log::info!("[pointsto] === Starting Flow Analysis ===");
        log::info!("[pointsto] Graph: {} nodes, {} edges", graph.node_count(), graph.edge_count());

        let (flow_edges, details) = Self::run_flow_analysis(graph);

        log::info!("[pointsto] === Analysis produced {} flow edges ===", flow_edges.len());

        let provenance = Provenance::new("pointsto", "0.1.0", "analysis");

        let mut flow_edges_added = 0;
        for fe in &flow_edges {
            if graph.has_edge_with_relation(fe.from, fe.to, &Relation::flow_to()) {
                continue;
            }
            graph.create_edge(fe.from, fe.to, Relation::flow_to(), fe.confidence, provenance.clone());
            flow_edges_added += 1;
        }
        log::info!("[pointsto] === {} FlowTo edges added ===", flow_edges_added);

        let flow_edge_refs: Vec<pointsto_verifier::FlowEdgeRef<'_>> = flow_edges.iter()
            .map(|fe| pointsto_verifier::FlowEdgeRef {
                from: fe.from,
                to: fe.to,
                confidence: fe.confidence,
                rule: fe.rule.as_str(),
            })
            .collect();

        let reachability = pointsto_verifier::compute_reachability(graph, &flow_edge_refs);
        log::info!("[pointsto] === Reachability computed for {} nodes ===", reachability.len());

        let annotations = pointsto_verifier::extract_annotations_from_graph(graph);
        let pointsto_summary = pointsto_verifier::build_pointsto_summary(graph, &reachability);
        let verification_results = pointsto_verifier::verify_annotations(&annotations, &pointsto_summary);

        self.cache_valid = true;
        self.state = ExecutorState::Completed;

        let command = format!("pointsto: annotations={}, flow_edges={}", annotations.len(), flow_edges.len());

        let prov = build_provenance(
            &self.descriptor.name,
            &self.descriptor.version,
            &self.descriptor.executor_type,
            &command,
            None,
            &context.dependency_provenances,
        );

        let mut output = ExecutorOutput::success(
            &context.task_config.name,
            0,
            flow_edges_added,
        ).with_provenance(prov);

        if !details.is_empty() {
            output.artifacts.insert(
                "flow_details".to_string(),
                serde_json::to_string(&details).unwrap_or_default(),
            );
        }

        if !verification_results.is_empty() {
            output.artifacts.insert(
                "verification".to_string(),
                serde_json::to_string(&verification_results).unwrap_or_default(),
            );
        }

        Ok(output)
    }

    fn reset(&mut self) {
        self.state = ExecutorState::Ready;
        self.cache_valid = false;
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
