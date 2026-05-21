use std::collections::HashMap;

use crate::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use crate::graph::{KShortestPathsResult, NodeId};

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
        };

        Self {
            descriptor,
            state: ExecutorState::Ready,
        }
    }

    pub fn find_k_shortest_paths_by_name(
        &self,
        blackboard: &crate::orchestrator::GlobalBlackboard,
        from: &str,
        to: &str,
        k: usize,
    ) -> Option<KShortestPathsResult> {
        let from_id = blackboard.find_node_id_by_prefix(from)?;
        let to_id = blackboard.find_node_id_by_prefix(to)?;
        Some(blackboard.graph().find_k_shortest_paths(from_id, to_id, k))
    }

    pub fn find_k_shortest_paths_by_id(
        &self,
        blackboard: &crate::orchestrator::GlobalBlackboard,
        from: NodeId,
        to: NodeId,
        k: usize,
    ) -> KShortestPathsResult {
        blackboard.graph().find_k_shortest_paths(from, to, k)
    }

    pub fn find_node_id(
        &self,
        blackboard: &crate::orchestrator::GlobalBlackboard,
        name: &str,
    ) -> Option<NodeId> {
        blackboard.find_node_id_by_prefix(name)
    }

    pub fn node_simple_name(
        &self,
        blackboard: &crate::orchestrator::GlobalBlackboard,
        id: NodeId,
    ) -> Option<String> {
        blackboard.graph().get_node(id).map(|n| {
            n.name.split('(').next().unwrap_or(&n.name).to_string()
        })
    }

    pub fn format_path(
        &self,
        blackboard: &crate::orchestrator::GlobalBlackboard,
        path: &[NodeId],
    ) -> String {
        path.iter()
            .filter_map(|&id| self.node_simple_name(blackboard, id))
            .collect::<Vec<_>>()
            .join(" -> ")
    }

    pub fn format_k_shortest_paths(
        &self,
        blackboard: &crate::orchestrator::GlobalBlackboard,
        result: &KShortestPathsResult,
        from: &str,
        to: &str,
    ) -> String {
        if result.unreachable {
            return format!("UNREACHABLE - No call path from '{}' to '{}'", from, to);
        }

        if result.paths.is_empty() {
            return format!("No paths found from '{}' to '{}'", from, to);
        }

        let mut lines = Vec::new();
        lines.push(format!("Found {} call path(s) from '{}' to '{}':", result.paths.len(), from, to));
        for (i, path) in result.paths.iter().enumerate() {
            lines.push(format!(
                "  Path {} (length {}): {}",
                i + 1,
                path.len() - 1,
                self.format_path(blackboard, path),
            ));
        }

        if result.paths.len() < 10 {
            lines.push(format!(
                "Note: Only {} path(s) found (requested 10). No more alternative call paths exist.",
                result.paths.len(),
            ));
        }

        lines.join("\n")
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
        let k: usize = context.task_config.params.get("k")
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);

        if from.is_empty() || to.is_empty() {
            self.state = ExecutorState::Failed("Missing 'from' or 'to' parameter".to_string());
            return Ok(ExecutorOutput::failure(
                &context.task_config.name,
                "GraphSearchExecutor requires 'from' and 'to' parameters",
            ));
        }

        let command = format!("k-shortest-paths: {} -> {} (k={})", from, to, k);

        match self.find_k_shortest_paths_by_name(&context.blackboard, &from, &to, k) {
            Some(result) => {
                let mut artifacts = HashMap::new();
                artifacts.insert("unreachable".to_string(), result.unreachable.to_string());
                artifacts.insert("path_count".to_string(), result.paths.len().to_string());

                for (i, path) in result.paths.iter().enumerate() {
                    artifacts.insert(
                        format!("path_{}", i),
                        self.format_path(&context.blackboard, path),
                    );
                }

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
}
