use aunic::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use aunic::graph::{NodeType, Provenance, Relation, Confidence};
use crate::jni_utils::{
    is_jni_bridge_function, jni_func_matches_java_method,
    find_llvm_impl_for_jni_bridge,
};

pub struct JniLinkerExecutor {
    descriptor: ExecutorDescriptor,
    state: ExecutorState,
    cache_valid: bool,
}

impl JniLinkerExecutor {
    pub fn new(name: &str, version: &str) -> Self {
        let descriptor = ExecutorDescriptor {
            name: name.to_string(),
            version: version.to_string(),
            executor_type: "jni_linker".to_string(),
            inputs: vec![
                DataDescriptor::new("methods", DataType::GraphNodes {
                    node_types: vec!["method".to_string()],
                }).from_executor("java_analyzer"),
                DataDescriptor::new("functions", DataType::GraphNodes {
                    node_types: vec!["function".to_string()],
                }).from_executor("c_cpp_analyzer"),
            ],
            outputs: vec![
                DataDescriptor::new("jni_edges", DataType::GraphEdges {
                    relations: vec!["jni_bridge".to_string()],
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

    pub fn with_java_executor(mut self, name: &str) -> Self {
        if let Some(input) = self.descriptor.inputs.iter_mut().find(|i| i.name == "methods") {
            input.from = Some(name.to_string());
        }
        self
    }

    pub fn with_cpp_executor(mut self, name: &str) -> Self {
        if let Some(input) = self.descriptor.inputs.iter_mut().find(|i| i.name == "functions") {
            input.from = Some(name.to_string());
        }
        self
    }
}

impl Executor for JniLinkerExecutor {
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
        let _timer = aunic::perf::ScopeTimer::new("jni_linker_execute");
        self.state = ExecutorState::Running;

        let command = format!("link jni: methods={} functions={}",
            context.dependency_provenances.iter()
                .filter(|p| p.compilation_phase == "java")
                .map(|p| p.id.clone())
                .collect::<Vec<_>>()
                .join(","),
            context.dependency_provenances.iter()
                .filter(|p| p.compilation_phase == "cpp")
                .map(|p| p.id.clone())
                .collect::<Vec<_>>()
                .join(","),
        );

        let graph = context.blackboard.graph();

        let function_nodes: Vec<(String, aunic::graph::NodeId)> = graph
            .find_nodes_by_type(&NodeType::new("function"))
            .into_iter()
            .map(|n| (n.name.clone(), n.id))
            .collect();

        let method_nodes: Vec<(String, aunic::graph::NodeId)> = graph
            .find_nodes_by_type(&NodeType::new("function"))
            .into_iter()
            .filter(|n| n.attributes.get("is_native").map(|v| v == "true").unwrap_or(false))
            .map(|n| (n.attributes.get("signature").cloned().unwrap_or(n.name.clone()), n.id))
            .collect();

        let mut jni_edges_added = 0;
        let provenance = Provenance::new("jni-linker", "0.1.0", "jni-bridge");

        for (func_sig, func_id) in &function_nodes {
            if !is_jni_bridge_function(func_sig) {
                continue;
            }

            for (method_sig, method_id) in &method_nodes {
                if !jni_func_matches_java_method(func_sig, method_sig) {
                    continue;
                }

                if graph.has_edge_with_relation(*method_id, *func_id, &Relation::jni_bridge()) {
                    continue;
                }
                graph.create_edge(
                    *method_id,
                    *func_id,
                    Relation::jni_bridge(),
                    Confidence::Must,
                    provenance.clone(),
                );
                jni_edges_added += 1;

                if let Some(llvm_impl_id) = find_llvm_impl_for_jni_bridge(graph, *func_id) {
                    if !graph.has_edge_with_relation(*func_id, llvm_impl_id, &Relation::jni_bridge()) {
                        graph.create_edge(
                            *func_id,
                            llvm_impl_id,
                            Relation::jni_bridge(),
                            Confidence::Must,
                            provenance.clone(),
                        );
                        jni_edges_added += 1;
                    }
                }
            }
        }

        self.cache_valid = true;
        self.state = ExecutorState::Completed;

        let prov = build_provenance(
            &self.descriptor.name,
            &self.descriptor.version,
            &self.descriptor.executor_type,
            &command,
            None,
            &context.dependency_provenances,
        );

        Ok(ExecutorOutput::success(&context.task_config.name, 0, jni_edges_added)
            .with_provenance(prov))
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
