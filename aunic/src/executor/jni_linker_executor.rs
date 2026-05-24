use std::collections::HashMap;

use crate::executor::{
    Executor, ExecutorDescriptor, ExecutorState, ExecutorOutput,
    TaskContext, CheckResult, DataDescriptor, DataType,
    build_provenance,
};
use crate::graph::{NodeType, Provenance, Relation, Confidence};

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
                    relations: vec!["calls".to_string()],
                }),
            ],
            incremental: false,
            spawn_thread: false,
            environment: crate::executor::EnvironmentConfig::default(),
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
        let _timer = crate::perf::ScopeTimer::new("jni_linker_execute");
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

        let method_nodes: Vec<(String, crate::graph::NodeId)> = graph
            .find_nodes_by_type(&NodeType::new("method"))
            .into_iter()
            .map(|n| (n.name.clone(), n.id))
            .collect();

        let function_nodes: Vec<(String, crate::graph::NodeId)> = graph
            .find_nodes_by_type(&NodeType::new("function"))
            .into_iter()
            .map(|n| (n.name.clone(), n.id))
            .collect();

        let mut jni_edges_added = 0;

        for (func_sig, func_id) in &function_nodes {
            let func_name = func_sig.split('(').next().unwrap_or("");

            if !func_name.starts_with("Java_") {
                continue;
            }

            let parts: Vec<&str> = func_name[5..].split('_').collect();
            if parts.len() < 3 {
                continue;
            }

            let java_method_name = parts.last().unwrap_or(&"");

            for (method_sig, method_id) in &method_nodes {
                let method_simple_name = method_sig.split('(').next().unwrap_or("");
                if method_simple_name == *java_method_name {
                    let provenance = Provenance::new("jni-linker", "0.1.0", "jni-bridge");
                    graph.create_edge(
                        *method_id,
                        *func_id,
                        Relation::Calls,
                        Confidence::Must,
                        provenance,
                    );
                    jni_edges_added += 1;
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

    fn set_environment(&mut self, env: crate::executor::EnvironmentConfig) {
        self.descriptor.environment = env;
    }

    fn set_inputs(&mut self, inputs: Vec<crate::executor::DataDescriptor>) {
        self.descriptor.inputs = inputs;
    }

    fn set_outputs(&mut self, outputs: Vec<crate::executor::DataDescriptor>) {
        self.descriptor.outputs = outputs;
    }
}
