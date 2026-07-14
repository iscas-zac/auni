use std::collections::HashMap;
use std::sync::Arc;

use dashmap::DashMap;

use crate::graph::Node;
use crate::orchestrator::FragmentNode;

pub trait NodeMergeStrategy: Send + Sync {
    fn name(&self) -> &str;
    fn semantic_key(&self, node_type: &str, attrs: &HashMap<String, String>) -> Option<String>;
    fn merge(&self, existing: &mut Node, incoming: &FragmentNode);
}

pub struct DefaultMergeStrategy;

impl NodeMergeStrategy for DefaultMergeStrategy {
    fn name(&self) -> &str {
        "default"
    }

    fn semantic_key(&self, _node_type: &str, _attrs: &HashMap<String, String>) -> Option<String> {
        None
    }

    fn merge(&self, existing: &mut Node, incoming: &FragmentNode) {
        let new_type = crate::graph::NodeType::new(&incoming.node_type);
        if existing.node_type.as_str() == "unknown" && incoming.node_type != "unknown" {
            existing.node_type = new_type;
        }
        for (k, v) in &incoming.attributes {
            if k != "name" {
                existing.attributes.insert(k.clone(), v.clone());
            }
        }
    }
}

pub struct SemanticKeyMergeStrategy;

impl NodeMergeStrategy for SemanticKeyMergeStrategy {
    fn name(&self) -> &str {
        "semantic_key"
    }

    fn semantic_key(&self, node_type: &str, attributes: &HashMap<String, String>) -> Option<String> {
        match node_type {
            "method" | "function" => attributes.get("name").map(|name| {
                let class = attributes.get("class").map_or_else(String::new, |c| format!("{}#", c));
                format!("{}method:{}", class, name)
            }),
            "parameter" => {
                let func = attributes.get("function")?.as_str();
                let index = attributes.get("index")?.as_str();
                Some(format!("{}#param:{}", func, index))
            }
            "cfg_entry" => {
                let func = attributes.get("function")?.as_str();
                Some(format!("{}#entry", func))
            }
            "basic_block" => {
                let func = attributes.get("function")?.as_str();
                let label = attributes.get("label").map(|s| s.as_str()).unwrap_or("");
                Some(format!("{}#bb:{}", func, label))
            }
            "instruction" => {
                let func = attributes.get("function")?.as_str();
                let text = attributes.get("text").map(|s| s.as_str()).unwrap_or("");
                Some(format!("{}#instr:{}", func, text))
            }
            "variable" => {
                let func = attributes.get("function")?.as_str();
                let name = attributes.get("name")?.as_str();
                Some(format!("{}#var:{}", func, name))
            }
            "identifier" => {
                let source = attributes.get("source")?.as_str();
                let start_line = attributes.get("start_line")?.as_str();
                let start_column = attributes.get("start_column")?.as_str();
                Some(format!("{}#ident:{}:{}", source, start_line, start_column))
            }
            "heap_object" => {
                let func = attributes.get("function")?.as_str();
                let obj_type = attributes.get("type")?.as_str();
                Some(format!("{}#heap:{}", func, obj_type))
            }
            _ => None,
        }
    }

    fn merge(&self, existing: &mut Node, incoming: &FragmentNode) {
        let new_type = crate::graph::NodeType::new(&incoming.node_type);
        if existing.node_type.as_str() == "unknown" && incoming.node_type != "unknown" {
            existing.node_type = new_type;
        }
        for (k, v) in &incoming.attributes {
            if k != "name" {
                existing.attributes.insert(k.clone(), v.clone());
            }
        }
    }
}

pub struct MergeStrategyRegistry {
    strategies: DashMap<String, Arc<dyn NodeMergeStrategy>>,
}

impl MergeStrategyRegistry {
    pub fn new() -> Self {
        let mut registry = Self {
            strategies: DashMap::new(),
        };
        registry.register(Arc::new(DefaultMergeStrategy));
        registry.register(Arc::new(SemanticKeyMergeStrategy));
        registry
    }

    pub fn register(&self, strategy: Arc<dyn NodeMergeStrategy>) {
        self.strategies.insert(strategy.name().to_string(), strategy);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn NodeMergeStrategy>> {
        self.strategies.get(name).map(|r| r.clone())
    }

    pub fn get_default(&self) -> Arc<dyn NodeMergeStrategy> {
        self.strategies.get("default").map(|r| r.clone()).unwrap()
    }
}