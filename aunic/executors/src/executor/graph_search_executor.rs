use std::collections::HashMap;

use aunic::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use aunic::graph::{NodeId, Relation, RichPath};

pub struct GraphSearchExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
}

impl GraphSearchExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "graph_search".to_string(),
            inputs: vec![
                DataDescriptor::new("graph", DataType::GraphNodes {
                    node_types: vec!["*".to_string()],
                }),
                DataDescriptor::new("edges", DataType::GraphEdges {
                    relations: vec!["*".to_string()],
                }),
            ],
            outputs: vec![
                DataDescriptor::new("results", DataType::QueryResult),
            ],
            incremental: false,
            spawn_thread: false,
            environment: aunic::executor::EnvironmentConfig::default(),
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
        }
    }

    pub fn find_path_by_name(
        &self,
        blackboard: &aunic::orchestrator::GlobalBlackboard,
        from: &str,
        to: &str,
    ) -> Option<RichPath> {
        let from_id = blackboard.find_node_id_by_prefix(from)?;
        let to_id = blackboard.find_node_id_by_prefix(to)?;
        let relations = [Relation::calls(), Relation::contains()];
        let raw_path = blackboard.graph().find_path_by_relations(from_id, to_id, Some(&relations))?;
        let filtered: Vec<NodeId> = raw_path.into_iter()
            .filter(|&id| {
                blackboard.graph().get_node(id)
                    .map(|n| n.node_type.as_str() == "method" || n.node_type.as_str() == "function")
                    .unwrap_or(false)
            })
            .collect();
        if filtered.is_empty() {
            return None;
        }
        let cycles = blackboard.graph().find_cycles_for_path(&filtered);
        Some(RichPath {
            base: filtered,
            cycles,
            unreachable: false,
        })
    }

    pub fn find_path_by_id(
        &self,
        blackboard: &aunic::orchestrator::GlobalBlackboard,
        from: NodeId,
        to: NodeId,
    ) -> Option<RichPath> {
        let relations = [Relation::calls(), Relation::contains()];
        let raw_path = blackboard.graph().find_path_by_relations(from, to, Some(&relations))?;
        let filtered: Vec<NodeId> = raw_path.into_iter()
            .filter(|&id| {
                blackboard.graph().get_node(id)
                    .map(|n| n.node_type.as_str() == "method" || n.node_type.as_str() == "function")
                    .unwrap_or(false)
            })
            .collect();
        if filtered.is_empty() {
            return None;
        }
        let cycles = blackboard.graph().find_cycles_for_path(&filtered);
        Some(RichPath {
            base: filtered,
            cycles,
            unreachable: false,
        })
    }

    pub fn find_node_id(
        &self,
        blackboard: &aunic::orchestrator::GlobalBlackboard,
        name: &str,
    ) -> Option<NodeId> {
        blackboard.find_node_id_by_prefix(name)
    }

    pub fn query_path_with_visits(
        &self,
        blackboard: &aunic::orchestrator::GlobalBlackboard,
        from: &str,
        to: &str,
        node_visits: &[(String, usize)],
    ) -> Option<String> {
        let rp = self.find_path_by_name(blackboard, from, to)?;

        let requirements: Vec<(NodeId, usize)> = node_visits.iter()
            .filter_map(|(name, count)| {
                blackboard.find_node_id_by_prefix(name).map(|id| (id, *count))
            })
            .collect();

        if requirements.is_empty() {
            return Some(rp.format_short(blackboard.graph()));
        }

        rp.with_node_visits(&requirements)
            .map(|path| {
                path.iter()
                    .filter_map(|&id| blackboard.graph().get_node(id).map(|n| {
                        n.name.split('(').next().unwrap_or(&n.name).to_string()
                    }))
                    .collect::<Vec<_>>()
                    .join(" -> ")
            })
    }
}

impl Executor for GraphSearchExecutor {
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

        let from = context.task_config.params.get("from").cloned().unwrap_or_default();
        let to = context.task_config.params.get("to").cloned().unwrap_or_default();

        if from.is_empty() || to.is_empty() {
            self.state = ExecutorState::Failed("Missing 'from' or 'to' parameter".to_string());
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                "GraphSearchExecutor requires 'from' and 'to' parameters",
            ));
        }

        let command = format!("shortest-path: {} -> {}", from, to);

        match self.find_path_by_name(&context.blackboard, &from, &to) {
            Some(rp) => {
                let mut artifacts = HashMap::new();
                artifacts.insert("unreachable".to_string(), "false".to_string());
                artifacts.insert("path_short".to_string(), rp.format_short(&context.blackboard.graph()));
                artifacts.insert("path_with_cycles".to_string(), rp.format_with_cycles(&context.blackboard.graph()));
                artifacts.insert("path_length".to_string(), rp.length().to_string());
                artifacts.insert("cycle_count".to_string(), rp.cycles.len().to_string());

                let prov = build_provenance(
                    &self.descriptor.name,
                    &self.descriptor.version,
                    &self.descriptor.executor_type,
                    &command,
                    None,
                    &context.dependency_provenances,
                );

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
            None => {
                let prov = build_provenance(
                    &self.descriptor.name,
                    &self.descriptor.version,
                    &self.descriptor.executor_type,
                    &command,
                    None,
                    &context.dependency_provenances,
                );

                self.state = ExecutorState::Completed;
                Ok(ExecutorOutput {
                    task_name: context.task_config.name.clone(),
                    success: true,
                    nodes_added: 0,
                    edges_added: 0,
                    error: None,
                    artifacts: {
                        let mut a = HashMap::new();
                        a.insert("unreachable".to_string(), "true".to_string());
                        a
                    },
                    provenance: Some(prov),
                })
            }
        }
    }

    fn reset(&mut self) {
        self.state = ExecutorState::Ready;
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
