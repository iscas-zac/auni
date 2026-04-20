use crate::graph::{Graph, NodeId, NodeType};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum TaskType {
    Internal(String),
    External {
        command: String,
        args: Vec<String>,
        working_dir: Option<PathBuf>,
        env_vars: HashMap<String, String>,
    },
}

#[derive(Debug, Clone)]
pub struct AnalysisTaskConfig {
    pub task_name: String,
    pub task_type: TaskType,
    pub description: String,
    pub input_files: Vec<PathBuf>,
    pub output_format: String,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct NodeMatchResult {
    pub matched_node_id: Option<NodeId>,
    pub confidence: MatchConfidence,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchConfidence {
    Exact,
    Fuzzy,
    None,
}

pub trait AnalysisTask {
    fn name(&self) -> &str;
    
    fn description(&self) -> &str;
    
    fn execute(
        &mut self,
        graph: &Graph,
        node_index: &mut NodeIndex,
    ) -> Result<AnalysisResult, String>;
    
    fn node_matcher(&self) -> Box<dyn NodeMatcher>;
}

pub trait NodeMatcher: Send + Sync {
    fn match_node(
        &self,
        node_type: &NodeType,
        node_name: &str,
        _graph: &Graph,
        node_index: &NodeIndex,
    ) -> NodeMatchResult;
    
    fn match_or_create(
        &self,
        node_type: NodeType,
        node_name: String,
        graph: &Graph,
        node_index: &mut NodeIndex,
    ) -> NodeId;
}

#[derive(Debug)]
pub struct AnalysisResult {
    pub nodes_added: usize,
    pub nodes_updated: usize,
    pub edges_added: usize,
    pub edges_updated: usize,
    pub metadata: HashMap<String, String>,
}

pub struct NodeIndex {
    type_name_index: HashMap<(NodeType, String), Vec<NodeId>>,
    name_index: HashMap<String, Vec<NodeId>>,
    type_index: HashMap<NodeType, Vec<NodeId>>,
}

impl NodeIndex {
    pub fn new(graph: &Graph) -> Self {
        let mut index = Self {
            type_name_index: HashMap::new(),
            name_index: HashMap::new(),
            type_index: HashMap::new(),
        };
        
        for node in graph.all_nodes() {
            index.add_node(&node.node_type, &node.name, node.id);
        }
        
        index
    }
    
    pub fn add_node(&mut self, node_type: &NodeType, name: &str, id: NodeId) {
        self.type_name_index
            .entry((node_type.clone(), name.to_string()))
            .or_insert_with(Vec::new)
            .push(id);
        
        self.name_index
            .entry(name.to_string())
            .or_insert_with(Vec::new)
            .push(id);
        
        self.type_index
            .entry(node_type.clone())
            .or_insert_with(Vec::new)
            .push(id);
    }
    
    pub fn find_by_type_and_name(&self, node_type: &NodeType, name: &str) -> Vec<NodeId> {
        self.type_name_index
            .get(&(node_type.clone(), name.to_string()))
            .cloned()
            .unwrap_or_default()
    }
    
    pub fn find_by_name(&self, name: &str) -> Vec<NodeId> {
        self.name_index
            .get(name)
            .cloned()
            .unwrap_or_default()
    }
    
    pub fn find_by_type(&self, node_type: &NodeType) -> Vec<NodeId> {
        self.type_index
            .get(node_type)
            .cloned()
            .unwrap_or_default()
    }
    
    pub fn contains_type_and_name(&self, node_type: &NodeType, name: &str) -> bool {
        self.type_name_index
            .contains_key(&(node_type.clone(), name.to_string()))
    }
}

pub struct DefaultNodeMatcher {
    pub node_type: NodeType,
}

impl NodeMatcher for DefaultNodeMatcher {
    fn match_node(
        &self,
        node_type: &NodeType,
        node_name: &str,
        graph: &Graph,
        node_index: &NodeIndex,
    ) -> NodeMatchResult {
        if node_type != &self.node_type {
            return NodeMatchResult {
                matched_node_id: None,
                confidence: MatchConfidence::None,
            };
        }
        
        let matches = node_index.find_by_type_and_name(node_type, node_name);
        if !matches.is_empty() {
            NodeMatchResult {
                matched_node_id: Some(matches[0]),
                confidence: MatchConfidence::Exact,
            }
        } else {
            let name_matches = node_index.find_by_name(node_name);
            if !name_matches.is_empty() {
                NodeMatchResult {
                    matched_node_id: Some(name_matches[0]),
                    confidence: MatchConfidence::Fuzzy,
                }
            } else {
                NodeMatchResult {
                    matched_node_id: None,
                    confidence: MatchConfidence::None,
                }
            }
        }
    }
    
    fn match_or_create(
        &self,
        node_type: NodeType,
        node_name: String,
        graph: &Graph,
        node_index: &mut NodeIndex,
    ) -> NodeId {
        let result = self.match_node(&node_type, &node_name, graph, node_index);
        match result.matched_node_id {
            Some(id) => id,
            None => {
                let new_id = graph.create_node(node_type.clone(), &node_name);
                node_index.add_node(&node_type, &node_name, new_id);
                new_id
            }
        }
    }
}

pub struct AnalysisTaskRunner {
    tasks: Vec<Box<dyn AnalysisTask>>,
    graph: Arc<Graph>,
    node_index: NodeIndex,
}

impl AnalysisTaskRunner {
    pub fn new(graph: Arc<Graph>) -> Self {
        let node_index = NodeIndex::new(&graph);
        Self {
            tasks: Vec::new(),
            graph,
            node_index,
        }
    }
    
    pub fn register_task(&mut self, task: Box<dyn AnalysisTask>) {
        self.tasks.push(task);
    }
    
    pub fn run_all(&mut self) -> Result<Vec<AnalysisResult>, String> {
        let mut results = Vec::new();
        
        for task in &mut self.tasks {
            let task_name = task.name().to_string();
            log::info!(target: "aunic::analysis", "Running analysis task: {}", task_name);
            
            match task.execute(&self.graph, &mut self.node_index) {
                Ok(result) => {
                    log::info!(
                        target: "aunic::analysis",
                        "Task {} completed: {} nodes added, {} nodes updated, {} edges added",
                        task_name,
                        result.nodes_added,
                        result.nodes_updated,
                        result.edges_added
                    );
                    results.push(result);
                }
                Err(e) => {
                    log::error!(
                        target: "aunic::analysis",
                        "Task {} failed: {}",
                        task_name,
                        e
                    );
                    return Err(format!("Task {} failed: {}", task_name, e));
                }
            }
        }
        
        Ok(results)
    }
    
    pub fn run_task_by_name(&mut self, task_name: &str) -> Result<AnalysisResult, String> {
        let task = self.tasks
            .iter_mut()
            .find(|t| t.name() == task_name)
            .ok_or_else(|| format!("Task not found: {}", task_name))?;
        
        task.execute(&self.graph, &mut self.node_index)
    }
}

pub fn load_task_config_from_toml(toml_path: &PathBuf) -> Result<Vec<AnalysisTaskConfig>, String> {
    let content = std::fs::read_to_string(toml_path)
        .map_err(|e| format!("Failed to read TOML file: {}", e))?;
    
    let config: TomlConfig = toml::from_str(&content)
        .map_err(|e| format!("Failed to parse TOML file: {}", e))?;
    
    Ok(config.tasks)
}

#[derive(Debug, serde::Deserialize)]
struct TomlConfig {
    tasks: Vec<AnalysisTaskConfig>,
}

impl<'de> serde::Deserialize<'de> for AnalysisTaskConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        struct TomlTaskConfig {
            name: String,
            #[serde(rename = "type")]
            task_type: String,
            description: Option<String>,
            command: Option<String>,
            args: Option<Vec<String>>,
            working_dir: Option<PathBuf>,
            internal_module: Option<String>,
            input_files: Option<Vec<PathBuf>>,
            output_format: Option<String>,
            depends_on: Option<Vec<String>>,
        }
        
        let helper = TomlTaskConfig::deserialize(deserializer)?;
        
        let task_type = if helper.task_type == "internal" {
            let module = helper.internal_module
                .ok_or_else(|| serde::de::Error::custom("internal_module required for internal tasks"))?;
            TaskType::Internal(module)
        } else if helper.task_type == "external" {
            let command = helper.command
                .ok_or_else(|| serde::de::Error::custom("command required for external tasks"))?;
            TaskType::External {
                command,
                args: helper.args.unwrap_or_default(),
                working_dir: helper.working_dir,
                env_vars: HashMap::new(),
            }
        } else {
            return Err(serde::de::Error::custom(format!("Unknown task type: {}", helper.task_type)));
        };
        
        Ok(AnalysisTaskConfig {
            task_name: helper.name,
            task_type,
            description: helper.description.unwrap_or_default(),
            input_files: helper.input_files.unwrap_or_default(),
            output_format: helper.output_format.unwrap_or_else(|| "json".to_string()),
            depends_on: helper.depends_on.unwrap_or_default(),
        })
    }
}
