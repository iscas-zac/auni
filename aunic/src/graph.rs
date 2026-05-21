use crate::location::FilePosition;
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeId(pub u64);

impl From<NodeId> for u64 {
    fn from(id: NodeId) -> u64 {
        id.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeType(pub String);

impl NodeType {
    pub fn new(type_name: impl Into<String>) -> Self {
        Self(type_name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for NodeType {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for NodeType {
    fn from(s: String) -> Self {
        Self(s)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub node_type: NodeType,
    pub name: String,
    pub source_location: Option<FilePosition>,
    pub binary_offset: Option<u64>,
}

impl Node {
    pub fn new(
        id: NodeId,
        node_type: impl Into<NodeType>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            id,
            node_type: node_type.into(),
            name: name.into(),
            source_location: None,
            binary_offset: None,
        }
    }

    pub fn with_source_location(mut self, location: FilePosition) -> Self {
        self.source_location = Some(location);
        self
    }

    pub fn with_binary_offset(mut self, offset: u64) -> Self {
        self.binary_offset = Some(offset);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Relation {
    PointsTo,
    Calls,
    ReturnsTo,
    ParameterTo,
    ArgumentTo,
    FieldAccess,
    DataFlow,
    ControlFlow,
    Alias,
    Contains,
    References,
    Custom(u32),
}

impl Relation {
    pub fn as_str(&self) -> &str {
        match self {
            Relation::PointsTo => "pointsto",
            Relation::Calls => "calls",
            Relation::ReturnsTo => "returns_to",
            Relation::ParameterTo => "parameter_to",
            Relation::ArgumentTo => "argument_to",
            Relation::FieldAccess => "field_access",
            Relation::DataFlow => "data_flow",
            Relation::ControlFlow => "control_flow",
            Relation::Alias => "alias",
            Relation::Contains => "contains",
            Relation::References => "references",
            Relation::Custom(_id) => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Confidence {
    Accurate,
    Must,
    May,
    MustNot,
    Probably,
}

impl Confidence {
    pub fn as_str(&self) -> &str {
        match self {
            Confidence::Accurate => "accurate",
            Confidence::Must => "must",
            Confidence::May => "may",
            Confidence::MustNot => "must_not",
            Confidence::Probably => "probably",
        }
    }

    pub fn is_definite(&self) -> bool {
        matches!(self, Confidence::Accurate | Confidence::Must | Confidence::MustNot)
    }

    pub fn is_positive(&self) -> bool {
        matches!(self, Confidence::Accurate | Confidence::Must | Confidence::Probably)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provenance {
    pub id: String,
    pub tool_name: String,
    pub tool_version: String,
    pub compilation_phase: String,
    pub command: String,
    pub environment: String,
    pub toolchain_version: String,
    pub timestamp: u64,
    #[serde(default)]
    pub source_hashes: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub git_commit: Option<String>,
    #[serde(default)]
    pub dependency_ids: Vec<String>,
}

impl Provenance {
    pub fn new(
        tool_name: impl Into<String>,
        tool_version: impl Into<String>,
        compilation_phase: impl Into<String>,
    ) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let tool_name = tool_name.into();
        let id = Self::generate_id(&tool_name, timestamp);

        Self {
            id,
            tool_name,
            tool_version: tool_version.into(),
            compilation_phase: compilation_phase.into(),
            command: String::new(),
            environment: String::new(),
            toolchain_version: String::new(),
            timestamp,
            source_hashes: std::collections::HashMap::new(),
            git_commit: None,
            dependency_ids: Vec::new(),
        }
    }

    fn generate_id(name: &str, timestamp: u64) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        name.hash(&mut hasher);
        timestamp.hash(&mut hasher);
        std::process::id().hash(&mut hasher);
        let hash = hasher.finish();
        format!("{:08x}-{:04x}", hash >> 32, hash & 0xFFFF)
    }

    pub fn with_unique_id(mut self, unique_key: &str) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        unique_key.hash(&mut hasher);
        let hash = hasher.finish();
        self.id = format!("{:08x}-{:04x}", hash >> 32, hash & 0xFFFF);
        self
    }

    pub fn with_command(mut self, cmd: impl Into<String>) -> Self {
        self.command = cmd.into();
        self
    }

    pub fn with_environment(mut self, env: impl Into<String>) -> Self {
        self.environment = env.into();
        self
    }

    pub fn with_toolchain_version(mut self, version: impl Into<String>) -> Self {
        self.toolchain_version = version.into();
        self
    }

    pub fn with_source_hash(mut self, path: &str, hash: &str) -> Self {
        self.source_hashes.insert(path.to_string(), hash.to_string());
        self
    }

    pub fn with_git_commit(mut self, commit: &str) -> Self {
        self.git_commit = Some(commit.to_string());
        self
    }

    pub fn with_dependency_id(mut self, id: &str) -> Self {
        self.dependency_ids.push(id.to_string());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    pub relation: Relation,
    pub confidence: Confidence,
    pub provenance: Provenance,
}

impl Edge {
    pub fn new(
        from: NodeId,
        to: NodeId,
        relation: Relation,
        confidence: Confidence,
        provenance: Provenance,
    ) -> Self {
        Self {
            from,
            to,
            relation,
            confidence,
            provenance,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KShortestPathsResult {
    pub paths: Vec<Vec<NodeId>>,
    pub unreachable: bool,
}

impl KShortestPathsResult {
    pub fn path_names(&self, graph: &Graph) -> Vec<Vec<String>> {
        self.paths
            .iter()
            .map(|path| {
                path.iter()
                    .filter_map(|&id| graph.get_node(id).map(|n| n.name.clone()))
                    .collect()
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EdgeId(pub u64);

pub struct Graph {
    nodes: DashMap<NodeId, Node>,
    edges: DashMap<EdgeId, Edge>,
    outgoing_edges: DashMap<NodeId, HashSet<EdgeId>>,
    incoming_edges: DashMap<NodeId, HashSet<EdgeId>>,
    next_node_id: AtomicU64,
    next_edge_id: AtomicU64,
}

impl Graph {
    pub fn new() -> Self {
        Self {
            nodes: DashMap::new(),
            edges: DashMap::new(),
            outgoing_edges: DashMap::new(),
            incoming_edges: DashMap::new(),
            next_node_id: AtomicU64::new(1),
            next_edge_id: AtomicU64::new(1),
        }
    }

    pub fn with_capacity(node_capacity: usize, edge_capacity: usize) -> Self {
        Self {
            nodes: DashMap::with_capacity(node_capacity),
            edges: DashMap::with_capacity(edge_capacity),
            outgoing_edges: DashMap::with_capacity(node_capacity),
            incoming_edges: DashMap::with_capacity(node_capacity),
            next_node_id: AtomicU64::new(1),
            next_edge_id: AtomicU64::new(1),
        }
    }

    pub fn add_node(&self, node: Node) -> NodeId {
        let id = node.id;
        self.nodes.insert(id, node);
        id
    }

    pub fn create_node(
        &self,
        node_type: impl Into<NodeType>,
        name: impl Into<String>,
    ) -> NodeId {
        let id = NodeId(self.next_node_id.fetch_add(1, Ordering::SeqCst));
        let node = Node::new(id, node_type, name);
        self.add_node(node);
        id
    }

    pub fn create_node_with_location(
        &self,
        node_type: impl Into<NodeType>,
        name: impl Into<String>,
        location: FilePosition,
    ) -> NodeId {
        let id = NodeId(self.next_node_id.fetch_add(1, Ordering::SeqCst));
        let node = Node::new(id, node_type, name).with_source_location(location);
        self.add_node(node);
        id
    }

    pub fn get_node(&self, id: NodeId) -> Option<Node> {
        self.nodes.get(&id).map(|n| n.clone())
    }

    pub fn update_node(&self, node: Node) -> bool {
        if self.nodes.contains_key(&node.id) {
            self.nodes.insert(node.id, node);
            true
        } else {
            false
        }
    }

    pub fn update_node_name(&self, id: NodeId, new_name: &str) -> bool {
        if let Some(mut node) = self.nodes.get(&id).map(|n| n.clone()) {
            node.name = new_name.to_string();
            self.nodes.insert(id, node);
            true
        } else {
            false
        }
    }

    pub fn remove_node(&self, id: NodeId) -> Option<Node> {
        if let Some((_, node)) = self.nodes.remove(&id) {
            if let Some((_, edge_ids)) = self.outgoing_edges.remove(&id) {
                for edge_id in edge_ids {
                    self.edges.remove(&edge_id);
                }
            }
            if let Some((_, edge_ids)) = self.incoming_edges.remove(&id) {
                for edge_id in edge_ids {
                    self.edges.remove(&edge_id);
                }
            }
            Some(node)
        } else {
            None
        }
    }

    pub fn add_edge(&self, edge: Edge) -> EdgeId {
        let id = EdgeId(self.next_edge_id.fetch_add(1, Ordering::SeqCst));
        
        self.outgoing_edges
            .entry(edge.from)
            .or_insert_with(HashSet::new)
            .insert(id);
        
        self.incoming_edges
            .entry(edge.to)
            .or_insert_with(HashSet::new)
            .insert(id);
        
        self.edges.insert(id, edge);
        id
    }

    pub fn create_edge(
        &self,
        from: NodeId,
        to: NodeId,
        relation: Relation,
        confidence: Confidence,
        provenance: Provenance,
    ) -> EdgeId {
        let edge = Edge::new(from, to, relation, confidence, provenance);
        self.add_edge(edge)
    }

    pub fn get_edge(&self, id: EdgeId) -> Option<Edge> {
        self.edges.get(&id).map(|e| e.clone())
    }

    pub fn remove_edge(&self, id: EdgeId) -> Option<Edge> {
        if let Some((_, edge)) = self.edges.remove(&id) {
            if let Some(mut outgoing) = self.outgoing_edges.get_mut(&edge.from) {
                outgoing.remove(&id);
            }
            if let Some(mut incoming) = self.incoming_edges.get_mut(&edge.to) {
                incoming.remove(&id);
            }
            Some(edge)
        } else {
            None
        }
    }

    pub fn outgoing_edges(&self, node_id: NodeId) -> Vec<Edge> {
        self.outgoing_edges
            .get(&node_id)
            .map(|edge_ids| {
                edge_ids
                    .iter()
                    .filter_map(|id| self.edges.get(id).map(|e| e.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn incoming_edges(&self, node_id: NodeId) -> Vec<Edge> {
        self.incoming_edges
            .get(&node_id)
            .map(|edge_ids| {
                edge_ids
                    .iter()
                    .filter_map(|id| self.edges.get(id).map(|e| e.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn successors(&self, node_id: NodeId) -> Vec<NodeId> {
        self.outgoing_edges(node_id)
            .iter()
            .map(|edge| edge.to)
            .collect()
    }

    pub fn predecessors(&self, node_id: NodeId) -> Vec<NodeId> {
        self.incoming_edges(node_id)
            .iter()
            .map(|edge| edge.from)
            .collect()
    }

    pub fn find_edges_by_relation(&self, relation: Relation) -> Vec<Edge> {
        self.edges
            .iter()
            .filter(|e| e.relation == relation)
            .map(|e| e.clone())
            .collect()
    }

    pub fn find_edges_by_confidence(&self, confidence: Confidence) -> Vec<Edge> {
        self.edges
            .iter()
            .filter(|e| e.confidence == confidence)
            .map(|e| e.clone())
            .collect()
    }

    pub fn find_nodes_by_type(&self, node_type: &NodeType) -> Vec<Node> {
        self.nodes
            .iter()
            .filter(|n| &n.node_type == node_type)
            .map(|n| n.clone())
            .collect()
    }

    pub fn find_nodes_by_name(&self, name: &str) -> Vec<Node> {
        self.nodes
            .iter()
            .filter(|n| n.name == name)
            .map(|n| n.clone())
            .collect()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn clear(&self) {
        self.nodes.clear();
        self.edges.clear();
        self.outgoing_edges.clear();
        self.incoming_edges.clear();
        self.next_node_id.store(1, Ordering::SeqCst);
        self.next_edge_id.store(1, Ordering::SeqCst);
    }

    pub fn all_nodes(&self) -> Vec<Node> {
        self.nodes.iter().map(|n| n.clone()).collect()
    }

    pub fn all_edges(&self) -> Vec<Edge> {
        self.edges.iter().map(|e| e.clone()).collect()
    }

    pub fn has_node(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn has_edge(&self, from: NodeId, to: NodeId) -> bool {
        self.outgoing_edges
            .get(&from)
            .map(|edges| {
                edges
                    .iter()
                    .any(|edge_id| self.edges.get(edge_id).map(|e| e.to == to).unwrap_or(false))
            })
            .unwrap_or(false)
    }

    pub fn find_path(&self, from: NodeId, to: NodeId) -> Option<Vec<NodeId>> {
        use std::collections::VecDeque;
        
        let mut visited = HashSet::new();
        let mut queue: VecDeque<(NodeId, Vec<NodeId>)> = VecDeque::new();
        
        visited.insert(from);
        queue.push_back((from, vec![from]));
        
        while let Some((current, path)) = queue.pop_front() {
            if current == to {
                return Some(path);
            }
            
            for successor in self.successors(current) {
                if !visited.contains(&successor) {
                    visited.insert(successor);
                    let mut new_path = path.clone();
                    new_path.push(successor);
                    queue.push_back((successor, new_path));
                }
            }
        }
        
        None
    }

    pub fn find_all_paths(&self, from: NodeId, to: NodeId, max_depth: usize) -> Vec<Vec<NodeId>> {
        fn dfs(
            graph: &Graph,
            current: NodeId,
            target: NodeId,
            path: &mut Vec<NodeId>,
            visited: &mut HashSet<NodeId>,
            results: &mut Vec<Vec<NodeId>>,
            max_depth: usize,
        ) {
            if path.len() > max_depth {
                return;
            }
            
            if current == target {
                results.push(path.clone());
                return;
            }
            
            for successor in graph.successors(current) {
                if !visited.contains(&successor) {
                    visited.insert(successor);
                    path.push(successor);
                    dfs(graph, successor, target, path, visited, results, max_depth);
                    path.pop();
                    visited.remove(&successor);
                }
            }
        }
        
        let mut results = Vec::new();
        let mut path = vec![from];
        let mut visited = HashSet::new();
        visited.insert(from);
        
        dfs(self, from, to, &mut path, &mut visited, &mut results, max_depth);
        
        results
    }

    pub fn reachable_nodes(&self, from: NodeId) -> HashSet<NodeId> {
        use std::collections::VecDeque;
        
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        
        visited.insert(from);
        queue.push_back(from);
        
        while let Some(current) = queue.pop_front() {
            for successor in self.successors(current) {
                if !visited.contains(&successor) {
                    visited.insert(successor);
                    queue.push_back(successor);
                }
            }
        }
        
        visited
    }

    pub fn reverse_reachable_nodes(&self, to: NodeId) -> HashSet<NodeId> {
        use std::collections::VecDeque;
        
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        
        visited.insert(to);
        queue.push_back(to);
        
        while let Some(current) = queue.pop_front() {
            for predecessor in self.predecessors(current) {
                if !visited.contains(&predecessor) {
                    visited.insert(predecessor);
                    queue.push_back(predecessor);
                }
            }
        }
        
        visited
    }

    pub fn find_k_shortest_paths(
        &self,
        from: NodeId,
        to: NodeId,
        k: usize,
    ) -> KShortestPathsResult {
        let first_path = match self.find_path(from, to) {
            Some(p) => p,
            None => {
                return KShortestPathsResult {
                    paths: Vec::new(),
                    unreachable: true,
                };
            }
        };

        let mut a_paths: Vec<Vec<NodeId>> = vec![first_path];
        let mut b_paths: Vec<(usize, Vec<NodeId>)> = Vec::new();

        for path_idx in 1..k {
            let prev_path = &a_paths[path_idx - 1];

            for spur_index in 0..prev_path.len().saturating_sub(1) {
                let spur_node = prev_path[spur_index];
                let root_path: Vec<NodeId> = prev_path[..=spur_index].to_vec();

                let mut removed_edges: HashSet<(NodeId, NodeId)> = HashSet::new();

                for path in &a_paths {
                    if path.len() > spur_index && path[..=spur_index] == root_path[..] {
                        if spur_index + 1 < path.len() {
                            removed_edges.insert((path[spur_index], path[spur_index + 1]));
                        }
                    }
                }

                let root_path_inner_nodes: HashSet<NodeId> =
                    root_path[..root_path.len().saturating_sub(1)]
                        .iter()
                        .copied()
                        .collect();

                let spur_path = self.find_path_with_exclusions(
                    spur_node,
                    to,
                    &removed_edges,
                    &root_path_inner_nodes,
                );

                if let Some(sp) = spur_path {
                    let mut total_path = root_path.clone();
                    total_path.extend_from_slice(&sp[1..]);

                    let cost = total_path.len();
                    if !b_paths.iter().any(|(_, p)| *p == total_path) {
                        b_paths.push((cost, total_path));
                    }
                }
            }

            if b_paths.is_empty() {
                break;
            }

            b_paths.sort_by_key(|(c, _)| *c);
            a_paths.push(b_paths.remove(0).1);
        }

        KShortestPathsResult {
            paths: a_paths,
            unreachable: false,
        }
    }

    fn find_path_with_exclusions(
        &self,
        from: NodeId,
        to: NodeId,
        excluded_edges: &HashSet<(NodeId, NodeId)>,
        excluded_nodes: &HashSet<NodeId>,
    ) -> Option<Vec<NodeId>> {
        use std::collections::VecDeque;

        let mut visited = HashSet::new();
        let mut queue: VecDeque<(NodeId, Vec<NodeId>)> = VecDeque::new();

        visited.insert(from);
        queue.push_back((from, vec![from]));

        while let Some((current, path)) = queue.pop_front() {
            if current == to {
                return Some(path);
            }

            for successor in self.successors(current) {
                if excluded_nodes.contains(&successor) {
                    continue;
                }
                if excluded_edges.contains(&(current, successor)) {
                    continue;
                }
                if !visited.contains(&successor) {
                    visited.insert(successor);
                    let mut new_path = path.clone();
                    new_path.push(successor);
                    queue.push_back((successor, new_path));
                }
            }
        }

        None
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_node_creation() {
        let node = Node::new(NodeId(1), "function", "main");
        assert_eq!(node.id, NodeId(1));
        assert_eq!(node.node_type.as_str(), "function");
        assert_eq!(node.name, "main");
        assert!(node.source_location.is_none());
        assert!(node.binary_offset.is_none());
    }

    #[test]
    fn test_node_with_location() {
        let location = FilePosition {
            file_id: crate::location::FileId(1),
            range: crate::location::TextRange::from_offsets(0, 10),
        };
        let node = Node::new(NodeId(1), "function", "main")
            .with_source_location(location.clone())
            .with_binary_offset(100);
        
        assert_eq!(node.source_location, Some(location));
        assert_eq!(node.binary_offset, Some(100));
    }

    #[test]
    fn test_relation() {
        assert_eq!(Relation::PointsTo.as_str(), "pointsto");
        assert_eq!(Relation::Calls.as_str(), "calls");
        assert_eq!(Relation::Custom(42).as_str(), "custom");
    }

    #[test]
    fn test_confidence() {
        assert!(Confidence::Must.is_definite());
        assert!(Confidence::Must.is_positive());
        assert!(!Confidence::May.is_definite());
        assert!(Confidence::Probably.is_positive());
        assert!(!Confidence::MustNot.is_positive());
    }

    #[test]
    fn test_provenance() {
        let prov = Provenance::new("aunic", "0.1.0", "analysis")
            .with_environment("linux")
            .with_toolchain_version("rustc 1.70");
        
        assert_eq!(prov.tool_name, "aunic");
        assert_eq!(prov.tool_version, "0.1.0");
        assert_eq!(prov.compilation_phase, "analysis");
        assert_eq!(prov.environment, "linux");
        assert_eq!(prov.toolchain_version, "rustc 1.70");
        assert!(prov.timestamp > 0);
    }

    #[test]
    fn test_graph_basic_operations() {
        let graph = Graph::new();
        
        let node1 = graph.create_node("function", "main");
        let node2 = graph.create_node("variable", "x");
        
        assert_eq!(graph.node_count(), 2);
        assert!(graph.has_node(node1));
        assert!(graph.has_node(node2));
        
        let prov = Provenance::new("test", "1.0", "test");
        let _edge = graph.create_edge(node1, node2, Relation::Calls, Confidence::Must, prov);
        
        assert_eq!(graph.edge_count(), 1);
        assert!(graph.has_edge(node1, node2));
        
        let successors = graph.successors(node1);
        assert_eq!(successors.len(), 1);
        assert_eq!(successors[0], node2);
        
        let predecessors = graph.predecessors(node2);
        assert_eq!(predecessors.len(), 1);
        assert_eq!(predecessors[0], node1);
    }

    #[test]
    fn test_graph_find_nodes() {
        let graph = Graph::new();
        
        graph.create_node("function", "main");
        graph.create_node("function", "helper");
        graph.create_node("variable", "x");
        
        let func_type = NodeType::new("function");
        let functions = graph.find_nodes_by_type(&func_type);
        assert_eq!(functions.len(), 2);
        
        let main_nodes = graph.find_nodes_by_name("main");
        assert_eq!(main_nodes.len(), 1);
    }

    #[test]
    fn test_graph_find_edges() {
        let graph = Graph::new();
        
        let n1 = graph.create_node("function", "f1");
        let n2 = graph.create_node("function", "f2");
        let n3 = graph.create_node("function", "f3");
        
        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::Calls, Confidence::May, prov.clone());
        graph.create_edge(n1, n3, Relation::DataFlow, Confidence::Must, prov);
        
        let call_edges = graph.find_edges_by_relation(Relation::Calls);
        assert_eq!(call_edges.len(), 2);
        
        let must_edges = graph.find_edges_by_confidence(Confidence::Must);
        assert_eq!(must_edges.len(), 2);
    }

    #[test]
    fn test_graph_path_finding() {
        let graph = Graph::new();
        
        let n1 = graph.create_node("node", "n1");
        let n2 = graph.create_node("node", "n2");
        let n3 = graph.create_node("node", "n3");
        let n4 = graph.create_node("node", "n4");
        
        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::DataFlow, Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::DataFlow, Confidence::Must, prov.clone());
        graph.create_edge(n3, n4, Relation::DataFlow, Confidence::Must, prov);
        
        let path = graph.find_path(n1, n4);
        assert!(path.is_some());
        let path = path.unwrap();
        assert_eq!(path.len(), 4);
        assert_eq!(path[0], n1);
        assert_eq!(path[3], n4);
        
        let all_paths = graph.find_all_paths(n1, n4, 10);
        assert_eq!(all_paths.len(), 1);
    }

    #[test]
    fn test_graph_reachable_nodes() {
        let graph = Graph::new();
        
        let n1 = graph.create_node("node", "n1");
        let n2 = graph.create_node("node", "n2");
        let n3 = graph.create_node("node", "n3");
        let n4 = graph.create_node("node", "n4");
        
        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::DataFlow, Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::DataFlow, Confidence::Must, prov.clone());
        graph.create_edge(n3, n4, Relation::DataFlow, Confidence::Must, prov);
        
        let reachable = graph.reachable_nodes(n1);
        assert_eq!(reachable.len(), 4);
        assert!(reachable.contains(&n1));
        assert!(reachable.contains(&n2));
        assert!(reachable.contains(&n3));
        assert!(reachable.contains(&n4));
        
        let reverse_reachable = graph.reverse_reachable_nodes(n4);
        assert_eq!(reverse_reachable.len(), 4);
    }

    #[test]
    fn test_graph_remove_operations() {
        let graph = Graph::new();
        
        let n1 = graph.create_node("node", "n1");
        let n2 = graph.create_node("node", "n2");
        
        let prov = Provenance::new("test", "1.0", "test");
        let edge_id = graph.create_edge(n1, n2, Relation::Calls, Confidence::Must, prov);
        
        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.edge_count(), 1);
        
        let removed_edge = graph.remove_edge(edge_id);
        assert!(removed_edge.is_some());
        assert_eq!(graph.edge_count(), 0);
        
        let removed_node = graph.remove_node(n1);
        assert!(removed_node.is_some());
        assert_eq!(graph.node_count(), 1);
        assert!(!graph.has_node(n1));
    }

    #[test]
    fn test_k_shortest_paths_simple() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "main");
        let n2 = graph.create_node("function", "foo");
        let n3 = graph.create_node("function", "bar");
        let n4 = graph.create_node("function", "baz");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(n2, n4, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(n1, n3, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(n3, n4, Relation::Calls, Confidence::Must, prov);

        let result = graph.find_k_shortest_paths(n1, n4, 10);
        assert!(!result.unreachable);
        assert_eq!(result.paths.len(), 2);

        assert!(result.paths.iter().any(|p| *p == vec![n1, n2, n4]));
        assert!(result.paths.iter().any(|p| *p == vec![n1, n3, n4]));
    }

    #[test]
    fn test_k_shortest_paths_unreachable() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "main");
        let n2 = graph.create_node("function", "foo");

        let result = graph.find_k_shortest_paths(n1, n2, 10);
        assert!(result.unreachable);
        assert!(result.paths.is_empty());
    }

    #[test]
    fn test_k_shortest_paths_single_path() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "a");
        let n2 = graph.create_node("function", "b");
        let n3 = graph.create_node("function", "c");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::Calls, Confidence::Must, prov);

        let result = graph.find_k_shortest_paths(n1, n3, 10);
        assert!(!result.unreachable);
        assert_eq!(result.paths.len(), 1);
        assert_eq!(result.paths[0], vec![n1, n2, n3]);
    }

    #[test]
    fn test_k_shortest_paths_multiple_routes() {
        let graph = Graph::new();

        let a = graph.create_node("function", "a");
        let b = graph.create_node("function", "b");
        let c = graph.create_node("function", "c");
        let d = graph.create_node("function", "d");
        let e = graph.create_node("function", "e");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(a, b, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(b, e, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(a, c, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(c, d, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(d, e, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(a, e, Relation::Calls, Confidence::Must, prov);

        let result = graph.find_k_shortest_paths(a, e, 10);
        assert!(!result.unreachable);
        assert_eq!(result.paths.len(), 3);

        assert_eq!(result.paths[0].len(), 2);
        assert!(result.paths[1].len() >= 3);
        assert!(result.paths[2].len() >= 3);
    }

    #[test]
    fn test_k_shortest_paths_path_names() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "main");
        let n2 = graph.create_node("function", "helper");
        let n3 = graph.create_node("function", "compute");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::Calls, Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::Calls, Confidence::Must, prov);

        let result = graph.find_k_shortest_paths(n1, n3, 10);
        let names = result.path_names(&graph);
        assert_eq!(names.len(), 1);
        assert_eq!(names[0], vec!["main".to_string(), "helper".to_string(), "compute".to_string()]);
    }
}
