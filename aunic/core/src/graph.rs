use crate::location::FilePosition;
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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
    #[serde(default)]
    pub attributes: HashMap<String, String>,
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
            attributes: HashMap::new(),
        }
    }

    pub fn with_source_location(mut self, location: FilePosition) -> Self {
        self.source_location = Some(location);
        self
    }

    pub fn with_attribute(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.attributes.insert(key.into(), value.into());
        self
    }

    pub fn with_binary_offset(mut self, offset: u64) -> Self {
        self.binary_offset = Some(offset);
        self
    }
}

/// Relation represents the semantic relationship between two nodes.
/// Implemented as a newtype over String to allow custom relations without code changes.
/// Predefined constants cover the standard set; users can create arbitrary relations
/// via `Relation::new("my_relation")`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Relation(pub String);

impl Relation {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Relation {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for Relation {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl std::fmt::Display for Relation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

// Predefined relation constants
impl Relation {
    // Data / pointer relations
    pub const POINTS_TO: &'static str = "points_to";
    pub const FLOW_TO: &'static str = "flow_to";
    pub const ALIAS: &'static str = "alias";
    pub const DATA_FLOW: &'static str = "data_flow";

    // Call relations
    pub const CALLS: &'static str = "calls";
    pub const RETURNS_TO: &'static str = "returns_to";

    // Parameter / argument relations
    pub const PARAMETER_TO: &'static str = "parameter_to";
    pub const ARGUMENT_TO: &'static str = "argument_to";

    // Assignment relations
    // An instruction (or function call return) assigns a value to a variable.
    // Used to reconstruct data-flow: variable --argument_to--> parameter,
    // function --returns_to--> variable, instruction --assigns--> variable.
    pub const ASSIGNS: &'static str = "assigns";

    // Access relations
    pub const FIELD_ACCESS: &'static str = "field_access";
    pub const REFERENCES: &'static str = "references";

    // Structural / containment relations
    pub const CONTAINS: &'static str = "contains";
    pub const ENTRY_OF: &'static str = "entry_of";
    pub const EXIT_OF: &'static str = "exit_of";

    // Control flow relations
    pub const CONTROL_FLOW: &'static str = "control_flow";
    pub const CF_TRUE: &'static str = "cf_true";
    pub const CF_FALSE: &'static str = "cf_false";
    pub const CF_UNCONDITIONAL: &'static str = "cf_unconditional";
    pub const CF_SWITCH: &'static str = "cf_switch";
    pub const CF_DEFAULT: &'static str = "cf_default";
    pub const CF_RETURN_FROM_CALL: &'static str = "cf_return_from_call";

    // Exception flow relations (Java)
    pub const THROWS: &'static str = "throws";
    pub const CATCHES: &'static str = "catches";

    // JNI / cross-language relations
    pub const JNI_BRIDGE: &'static str = "jni_bridge";

    // Network / command relations
    pub const COMMAND_CALL: &'static str = "command_call";
    pub const PORT_BIND: &'static str = "port_bind";
    pub const PORT_CONNECT: &'static str = "port_connect";

    /// Parse a relation name string. Returns a Relation with the given name.
    /// For backward compatibility, recognizes legacy names.
    pub fn from_name(name: &str) -> Self {
        let normalized = match name {
            "pointsto" => "points_to",
            other => other,
        };
        Self::new(normalized)
    }

    // Convenience constructors from static names
    pub fn calls() -> Self { Self::new(Self::CALLS) }
    pub fn contains() -> Self { Self::new(Self::CONTAINS) }
    pub fn control_flow() -> Self { Self::new(Self::CONTROL_FLOW) }
    pub fn cf_true() -> Self { Self::new(Self::CF_TRUE) }
    pub fn cf_false() -> Self { Self::new(Self::CF_FALSE) }
    pub fn cf_unconditional() -> Self { Self::new(Self::CF_UNCONDITIONAL) }
    pub fn cf_switch() -> Self { Self::new(Self::CF_SWITCH) }
    pub fn cf_default() -> Self { Self::new(Self::CF_DEFAULT) }
    pub fn cf_return_from_call() -> Self { Self::new(Self::CF_RETURN_FROM_CALL) }
    pub fn throws() -> Self { Self::new(Self::THROWS) }
    pub fn catches() -> Self { Self::new(Self::CATCHES) }
    pub fn points_to() -> Self { Self::new(Self::POINTS_TO) }
    pub fn flow_to() -> Self { Self::new(Self::FLOW_TO) }
    pub fn data_flow() -> Self { Self::new(Self::DATA_FLOW) }
    pub fn parameter_to() -> Self { Self::new(Self::PARAMETER_TO) }
    pub fn argument_to() -> Self { Self::new(Self::ARGUMENT_TO) }
    pub fn assigns() -> Self { Self::new(Self::ASSIGNS) }
    pub fn returns_to() -> Self { Self::new(Self::RETURNS_TO) }
    pub fn field_access() -> Self { Self::new(Self::FIELD_ACCESS) }
    pub fn alias() -> Self { Self::new(Self::ALIAS) }
    pub fn references() -> Self { Self::new(Self::REFERENCES) }
    pub fn jni_bridge() -> Self { Self::new(Self::JNI_BRIDGE) }
    pub fn command_call() -> Self { Self::new(Self::COMMAND_CALL) }
    pub fn port_bind() -> Self { Self::new(Self::PORT_BIND) }
    pub fn port_connect() -> Self { Self::new(Self::PORT_CONNECT) }
    pub fn entry_of() -> Self { Self::new(Self::ENTRY_OF) }
    pub fn exit_of() -> Self { Self::new(Self::EXIT_OF) }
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
    #[serde(default)]
    pub tool_dependencies: Option<String>,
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
            tool_dependencies: None,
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

    pub fn with_tool_dependencies(mut self, deps: String) -> Self {
        self.tool_dependencies = Some(deps);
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
    #[serde(default)]
    pub attributes: HashMap<String, String>,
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
            attributes: HashMap::new(),
        }
    }

    pub fn with_attributes(mut self, attrs: HashMap<String, String>) -> Self {
        self.attributes = attrs;
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CycleAnchor {
    pub anchor_index: usize,
    pub cycle: Vec<NodeId>,
}

impl CycleAnchor {
    pub fn new(anchor_index: usize, cycle: Vec<NodeId>) -> Self {
        Self { anchor_index, cycle }
    }

    pub fn contains_node(&self, node_id: NodeId) -> bool {
        self.cycle.contains(&node_id)
    }

    pub fn visits_of(&self, node_id: NodeId) -> usize {
        if self.cycle.len() <= 1 {
            return 0;
        }
        self.cycle[1..].iter().filter(|&&n| n == node_id).count()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RichPath {
    pub base: Vec<NodeId>,
    pub cycles: Vec<CycleAnchor>,
    pub unreachable: bool,
}

impl RichPath {
    pub fn unreachable() -> Self {
        Self {
            base: Vec::new(),
            cycles: Vec::new(),
            unreachable: true,
        }
    }

    pub fn shortest(&self) -> &[NodeId] {
        &self.base
    }

    pub fn length(&self) -> usize {
        if self.base.is_empty() { 0 } else { self.base.len() - 1 }
    }

    pub fn node_visits_in_base(&self, node_id: NodeId) -> usize {
        self.base.iter().filter(|&&n| n == node_id).count()
    }

    pub fn cycles_through(&self, node_id: NodeId) -> Vec<&CycleAnchor> {
        self.cycles.iter().filter(|c| c.contains_node(node_id)).collect()
    }

    pub fn with_node_visits(&self, requirements: &[(NodeId, usize)]) -> Option<Vec<NodeId>> {
        if self.unreachable || self.base.is_empty() {
            return None;
        }

        let mut path = self.base.clone();
        let mut insertions: Vec<(usize, Vec<NodeId>)> = Vec::new();

        for &(node_id, required_count) in requirements {
            let base_count = self.node_visits_in_base(node_id);
            if base_count >= required_count {
                continue;
            }

            let remaining = required_count - base_count;
            let available: Vec<&CycleAnchor> = self.cycles_through(node_id);
            if available.is_empty() {
                return None;
            }

            let mut still_need = remaining;
            for anchor in &available {
                if still_need == 0 { break; }
                let per_visit = anchor.visits_of(node_id);
                let times = (still_need + per_visit - 1) / per_visit;
                for _ in 0..times {
                    insertions.push((anchor.anchor_index, anchor.cycle.clone()));
                }
                still_need = still_need.saturating_sub(times * per_visit);
            }
            if still_need > 0 {
                return None;
            }
        }

        if insertions.is_empty() {
            return Some(path);
        }

        insertions.sort_by_key(|(idx, _)| *idx);
        let mut offset = 0usize;
        for (anchor_idx, cycle) in insertions {
            let insert_at = anchor_idx + 1 + offset;
            if cycle.len() > 1 {
                path.splice(insert_at..insert_at, cycle[1..].iter().copied());
                offset += cycle.len() - 1;
            }
        }

        Some(path)
    }

    pub fn format_short(&self, graph: &Graph) -> String {
        if self.unreachable {
            return "UNREACHABLE".to_string();
        }
        self.base.iter()
            .filter_map(|&id| graph.get_node(id).map(|n| {
                n.name.split('(').next().unwrap_or(&n.name).to_string()
            }))
            .collect::<Vec<_>>()
            .join(" -> ")
    }

    pub fn format_with_cycles(&self, graph: &Graph) -> String {
        if self.unreachable {
            return "UNREACHABLE".to_string();
        }
        if self.cycles.is_empty() {
            return self.format_short(graph);
        }

        let mut parts: Vec<String> = Vec::new();
        let mut cycle_map: std::collections::HashMap<usize, Vec<&CycleAnchor>> = std::collections::HashMap::new();
        for c in &self.cycles {
            cycle_map.entry(c.anchor_index).or_default().push(c);
        }

        for (i, &node_id) in self.base.iter().enumerate() {
            let name = graph.get_node(node_id)
                .map(|n| n.name.split('(').next().unwrap_or(&n.name).to_string())
                .unwrap_or_else(|| format!("{:?}", node_id));
            parts.push(name);

            if let Some(anchors) = cycle_map.get(&i) {
                for anchor in anchors {
                    let cycle_str: Vec<String> = anchor.cycle.iter()
                        .filter_map(|&nid| graph.get_node(nid).map(|n| {
                            n.name.split('(').next().unwrap_or(&n.name).to_string()
                        }))
                        .collect();
                    parts.push(format!("[{}]", cycle_str.join(" -> ")));
                }
            }
        }

        parts.join(" -> ")
    }

    pub fn format_summary(&self, graph: &Graph) -> String {
        if self.unreachable {
            return "UNREACHABLE".to_string();
        }
        let mut lines = Vec::new();
        lines.push(format!(
            "Path: {} (length {})",
            self.format_short(graph),
            self.length()
        ));
        if !self.cycles.is_empty() {
            lines.push(format!("  {} cycle(s) available for extension:", self.cycles.len()));
            for (i, anchor) in self.cycles.iter().enumerate() {
                let anchor_name = graph.get_node(self.base[anchor.anchor_index])
                    .map(|n| n.name.split('(').next().unwrap_or(&n.name).to_string())
                    .unwrap_or_else(|| format!("{:?}", self.base[anchor.anchor_index]));
                let cycle_str: Vec<String> = anchor.cycle.iter()
                    .filter_map(|&nid| graph.get_node(nid).map(|n| {
                        n.name.split('(').next().unwrap_or(&n.name).to_string()
                    }))
                    .collect();
                lines.push(format!(
                    "    cycle {}: at {} -> [{}]",
                    i + 1, anchor_name, cycle_str.join(" -> ")
                ));
            }
        }
        lines.join("\n")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EdgeId(pub u64);

pub struct Graph {
    nodes: DashMap<NodeId, Node>,
    edges: DashMap<EdgeId, Edge>,
    outgoing: DashMap<NodeId, Vec<(NodeId, EdgeId)>>,
    incoming: DashMap<NodeId, Vec<(NodeId, EdgeId)>>,
    next_node_id: AtomicU64,
    next_edge_id: AtomicU64,
}

impl Graph {
    pub fn new() -> Self {
        Self {
            nodes: DashMap::new(),
            edges: DashMap::new(),
            outgoing: DashMap::new(),
            incoming: DashMap::new(),
            next_node_id: AtomicU64::new(1),
            next_edge_id: AtomicU64::new(1),
        }
    }

    pub fn with_capacity(node_capacity: usize, edge_capacity: usize) -> Self {
        Self {
            nodes: DashMap::with_capacity(node_capacity),
            edges: DashMap::with_capacity(edge_capacity),
            outgoing: DashMap::with_capacity(node_capacity),
            incoming: DashMap::with_capacity(node_capacity),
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

    pub fn set_node_attribute(&self, id: NodeId, key: impl Into<String>, value: impl Into<String>) {
        if let Some(mut node) = self.nodes.get_mut(&id) {
            node.attributes.insert(key.into(), value.into());
        }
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
            if let Some((_, adj)) = self.outgoing.remove(&id) {
                for (_, edge_id) in adj {
                    self.edges.remove(&edge_id);
                }
            }
            if let Some((_, adj)) = self.incoming.remove(&id) {
                for (_, edge_id) in adj {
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
        let from = edge.from;
        let to = edge.to;

        self.outgoing
            .entry(from)
            .or_insert_with(Vec::new)
            .push((to, id));

        self.incoming
            .entry(to)
            .or_insert_with(Vec::new)
            .push((from, id));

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

    pub fn create_edge_with_attributes(
        &self,
        from: NodeId,
        to: NodeId,
        relation: Relation,
        confidence: Confidence,
        provenance: Provenance,
        attributes: HashMap<String, String>,
    ) -> EdgeId {
        let edge = Edge::new(from, to, relation, confidence, provenance)
            .with_attributes(attributes);
        self.add_edge(edge)
    }

    pub fn get_edge(&self, id: EdgeId) -> Option<Edge> {
        self.edges.get(&id).map(|e| e.clone())
    }

    pub fn remove_edge(&self, id: EdgeId) -> Option<Edge> {
        if let Some((_, edge)) = self.edges.remove(&id) {
            if let Some(mut adj) = self.outgoing.get_mut(&edge.from) {
                adj.retain(|(_, eid)| *eid != id);
            }
            if let Some(mut adj) = self.incoming.get_mut(&edge.to) {
                adj.retain(|(_, eid)| *eid != id);
            }
            Some(edge)
        } else {
            None
        }
    }

    pub fn outgoing_edges(&self, node_id: NodeId) -> Vec<Edge> {
        self.outgoing
            .get(&node_id)
            .map(|adj| {
                adj.iter()
                    .filter_map(|(_, eid)| self.edges.get(eid).map(|e| e.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn incoming_edges(&self, node_id: NodeId) -> Vec<Edge> {
        self.incoming
            .get(&node_id)
            .map(|adj| {
                adj.iter()
                    .filter_map(|(_, eid)| self.edges.get(eid).map(|e| e.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn successors(&self, node_id: NodeId) -> Vec<NodeId> {
        self.outgoing
            .get(&node_id)
            .map(|adj| adj.iter().map(|(nid, _)| *nid).collect())
            .unwrap_or_default()
    }

    pub fn successors_by_relation(&self, node_id: NodeId, relation: Relation) -> Vec<NodeId> {
        self.outgoing
            .get(&node_id)
            .map(|adj| {
                adj.iter()
                    .filter(|(_, eid)| {
                        self.edges.get(eid).map(|e| e.relation == relation).unwrap_or(false)
                    })
                    .map(|(nid, _)| *nid)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn predecessors(&self, node_id: NodeId) -> Vec<NodeId> {
        self.incoming
            .get(&node_id)
            .map(|adj| adj.iter().map(|(nid, _)| *nid).collect())
            .unwrap_or_default()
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

    // ── Hierarchy / Containment API ──

    /// Get all children of a node connected by a specific relation (e.g., contains).
    pub fn children(&self, parent_id: NodeId, relation: &Relation) -> Vec<NodeId> {
        self.outgoing
            .get(&parent_id)
            .map(|adj| {
                adj.iter()
                    .filter(|(_, eid)| {
                        self.edges.get(eid).map(|e| &e.relation == relation).unwrap_or(false)
                    })
                    .map(|(nid, _)| *nid)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get the parent of a node connected by a specific relation (e.g., contains).
    /// Returns the first matching parent, since a node typically has one parent per relation.
    pub fn parent(&self, child_id: NodeId, relation: &Relation) -> Option<NodeId> {
        self.incoming
            .get(&child_id)
            .and_then(|adj| {
                adj.iter()
                    .find(|(_, eid)| {
                        self.edges.get(eid).map(|e| &e.relation == relation).unwrap_or(false)
                    })
                    .map(|(nid, _)| *nid)
            })
    }

    /// Check if `parent_id` contains `child_id` via the `contains` relation.
    pub fn contains_node(&self, parent_id: NodeId, child_id: NodeId) -> bool {
        self.outgoing
            .get(&parent_id)
            .map(|adj| {
                adj.iter().any(|(nid, eid)| {
                    *nid == child_id &&
                    self.edges.get(eid).map(|e| e.relation.0 == Relation::CONTAINS).unwrap_or(false)
                })
            })
            .unwrap_or(false)
    }

    /// Get the entry block of a function/method.
    /// Looks for a `contains` edge from the function to a basic_block
    /// that also has an `entry_of` edge back to the function.
    pub fn entry_block(&self, function_id: NodeId) -> Option<NodeId> {
        let contains_rel = Relation::contains();
        let children = self.children(function_id, &contains_rel);
        for child_id in children {
            if let Some(edges) = self.incoming.get(&child_id) {
                for (_, eid) in edges.iter() {
                    if let Some(e) = self.edges.get(eid) {
                        if e.relation.0 == Relation::ENTRY_OF && e.from == child_id && e.to == function_id {
                            return Some(child_id);
                        }
                    }
                }
            }
        }
        // Fallback: return the first basic_block child
        for child_id in self.children(function_id, &contains_rel) {
            if let Some(node) = self.get_node(child_id) {
                if node.node_type.as_str() == "basic_block" {
                    return Some(child_id);
                }
            }
        }
        None
    }

    /// Get the exit block(s) of a function/method.
    pub fn exit_blocks(&self, function_id: NodeId) -> Vec<NodeId> {
        let contains_rel = Relation::contains();
        let children = self.children(function_id, &contains_rel);
        let mut exits = Vec::new();
        for child_id in children {
            if let Some(edges) = self.incoming.get(&child_id) {
                for (_, eid) in edges.iter() {
                    if let Some(e) = self.edges.get(eid) {
                        if e.relation.0 == Relation::EXIT_OF && e.from == child_id && e.to == function_id {
                            exits.push(child_id);
                            break;
                        }
                    }
                }
            }
        }
        exits
    }

    /// Check if a node belongs to a specific parent via the `contains` relation.
    /// Walks up the containment hierarchy.
    pub fn belongs_to(&self, node_id: NodeId, ancestor_id: NodeId) -> bool {
        let contains_rel = Relation::contains();
        let mut current = node_id;
        let mut visited = HashSet::new();
        while let Some(parent_id) = self.parent(current, &contains_rel) {
            if parent_id == ancestor_id {
                return true;
            }
            if !visited.insert(parent_id) {
                break; // cycle detection
            }
            current = parent_id;
        }
        false
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn estimated_memory_bytes(&self) -> usize {
        let node_size: usize = self.nodes.iter().map(|n| {
            8 + 8 + n.node_type.0.len() + n.name.len() + 16 + 8
        }).sum();
        let edge_size: usize = self.edges.iter().map(|e| {
            8 + 8 + 4 + 4 + e.provenance.id.len()
                + e.provenance.tool_name.len()
                + e.provenance.tool_version.len()
                + e.provenance.compilation_phase.len()
                + e.provenance.command.len()
                + e.provenance.environment.len()
                + e.provenance.toolchain_version.len()
                + e.provenance.source_hashes.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>()
                + e.provenance.git_commit.as_ref().map(|s| s.len()).unwrap_or(0)
                + e.provenance.dependency_ids.iter().map(|s| s.len()).sum::<usize>()
        }).sum();
        let adj_size: usize = self.outgoing.iter().map(|entry| {
            8 + entry.value().len() * 16
        }).sum::<usize>() + self.incoming.iter().map(|entry| {
            8 + entry.value().len() * 16
        }).sum::<usize>();
        let dashmap_overhead = (self.nodes.len() + self.edges.len()
            + self.outgoing.len() + self.incoming.len()) * 64;
        node_size + edge_size + adj_size + dashmap_overhead
    }

    pub fn log_stats(&self, label: &str) {
        let mem = self.estimated_memory_bytes();
        log::info!(
            target: "aunic::perf",
            "[graph::{}] nodes={} edges={} mem={}",
            label, self.node_count(), self.edge_count(),
            crate::perf::format_bytes(mem),
        );
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn clear(&self) {
        self.nodes.clear();
        self.edges.clear();
        self.outgoing.clear();
        self.incoming.clear();
        self.next_node_id.store(1, Ordering::SeqCst);
        self.next_edge_id.store(1, Ordering::SeqCst);
    }

    pub fn all_nodes(&self) -> Vec<Node> {
        self.nodes.iter().map(|n| n.clone()).collect()
    }

    pub fn all_edges(&self) -> Vec<Edge> {
        self.edges.iter().map(|e| e.clone()).collect()
    }

    pub fn all_edges_with_ids(&self) -> Vec<(EdgeId, Edge)> {
        self.edges.iter().map(|e| (*e.key(), e.value().clone())).collect()
    }

    pub fn has_node(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn has_edge(&self, from: NodeId, to: NodeId) -> bool {
        self.outgoing
            .get(&from)
            .map(|adj| adj.iter().any(|(nid, _)| *nid == to))
            .unwrap_or(false)
    }

    /// Check if an edge with the given relation exists between two nodes.
    pub fn has_edge_with_relation(&self, from: NodeId, to: NodeId, relation: &Relation) -> bool {
        self.outgoing
            .get(&from)
            .map(|adj| {
                adj.iter().any(|(nid, eid)| {
                    *nid == to && self.edges.get(eid).map(|e| &e.relation == relation).unwrap_or(false)
                })
            })
            .unwrap_or(false)
    }

    pub fn find_path(&self, from: NodeId, to: NodeId) -> Option<Vec<NodeId>> {
        self.find_path_by_relations(from, to, None)
    }

    pub fn find_path_by_relations(&self, from: NodeId, to: NodeId, relations: Option<&[Relation]>) -> Option<Vec<NodeId>> {
        use std::collections::VecDeque;
        
        let mut visited = HashSet::new();
        let mut queue: VecDeque<(NodeId, Vec<NodeId>)> = VecDeque::new();
        
        visited.insert(from);
        queue.push_back((from, vec![from]));
        
        while let Some((current, path)) = queue.pop_front() {
            if current == to {
                return Some(path);
            }
            
            let next: Vec<NodeId> = if let Some(rels) = relations {
                rels.iter()
                    .flat_map(|rel| self.successors_by_relation(current, rel.clone()))
                    .collect()
            } else {
                self.successors(current)
            };

            for successor in next {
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

    pub fn find_shortest_path(&self, from: NodeId, to: NodeId) -> Option<RichPath> {
        self.find_shortest_path_by_relations(from, to, None)
    }

    pub fn find_shortest_path_by_relations(&self, from: NodeId, to: NodeId, relations: Option<&[Relation]>) -> Option<RichPath> {
        let _timer = crate::perf::ScopeTimer::new(format!(
            "find_shortest_path(nodes={}, edges={})",
            self.node_count(), self.edge_count()
        ));

        let base = self.find_path_by_relations(from, to, relations)?;
        let cycles = self.find_cycles_for_path(&base);
        Some(RichPath {
            base,
            cycles,
            unreachable: false,
        })
    }

    pub fn find_cycles_from(&self, start: NodeId, max_depth: usize) -> Vec<Vec<NodeId>> {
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

            for successor in graph.successors(current) {
                if successor == target {
                    let mut cycle = path.clone();
                    cycle.push(target);
                    results.push(cycle);
                } else if !visited.contains(&successor) {
                    visited.insert(successor);
                    path.push(successor);
                    dfs(graph, successor, target, path, visited, results, max_depth);
                    path.pop();
                    visited.remove(&successor);
                }
            }
        }

        let mut results = Vec::new();
        let mut path = vec![start];
        let mut visited = HashSet::new();
        visited.insert(start);

        dfs(self, start, start, &mut path, &mut visited, &mut results, max_depth);

        results
    }

    pub fn find_cycles_for_path(&self, base: &Vec<NodeId>) -> Vec<CycleAnchor> {
        let max_cycle_depth = 8;
        let mut anchors = Vec::new();

        for (idx, &node_id) in base.iter().enumerate() {
            let cycles = self.find_cycles_from(node_id, max_cycle_depth);
            for cycle in cycles {
                anchors.push(CycleAnchor::new(idx, cycle));
            }
        }

        let mut seen: HashSet<Vec<NodeId>> = HashSet::new();
        anchors.retain(|a| seen.insert(a.cycle.clone()));

        anchors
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
        assert_eq!(Relation::points_to().as_str(), "points_to");
        assert_eq!(Relation::calls().as_str(), "calls");
        assert_eq!(Relation::new("custom").as_str(), "custom");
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
        let _edge = graph.create_edge(node1, node2, Relation::calls(), Confidence::Must, prov);
        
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
        graph.create_edge(n1, n2, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::calls(), Confidence::May, prov.clone());
        graph.create_edge(n1, n3, Relation::data_flow(), Confidence::Must, prov);
        
        let call_edges = graph.find_edges_by_relation(Relation::calls());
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
        graph.create_edge(n1, n2, Relation::data_flow(), Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::data_flow(), Confidence::Must, prov.clone());
        graph.create_edge(n3, n4, Relation::data_flow(), Confidence::Must, prov);
        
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
        graph.create_edge(n1, n2, Relation::data_flow(), Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::data_flow(), Confidence::Must, prov.clone());
        graph.create_edge(n3, n4, Relation::data_flow(), Confidence::Must, prov);
        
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
        let edge_id = graph.create_edge(n1, n2, Relation::calls(), Confidence::Must, prov);
        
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
    fn test_find_shortest_path_simple() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "main");
        let n2 = graph.create_node("function", "foo");
        let n3 = graph.create_node("function", "bar");
        let n4 = graph.create_node("function", "baz");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(n2, n4, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(n1, n3, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(n3, n4, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(n1, n4).unwrap();
        assert!(rp.base == vec![n1, n2, n4] || rp.base == vec![n1, n3, n4]);
    }

    #[test]
    fn test_find_shortest_path_unreachable() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "main");
        let n2 = graph.create_node("function", "foo");

        assert!(graph.find_shortest_path(n1, n2).is_none());
    }

    #[test]
    fn test_find_shortest_path_single_path() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "a");
        let n2 = graph.create_node("function", "b");
        let n3 = graph.create_node("function", "c");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(n1, n3).unwrap();
        assert_eq!(rp.base, vec![n1, n2, n3]);
    }

    #[test]
    fn test_find_shortest_path_prefers_direct() {
        let graph = Graph::new();

        let a = graph.create_node("function", "a");
        let b = graph.create_node("function", "b");
        let c = graph.create_node("function", "c");
        let d = graph.create_node("function", "d");
        let e = graph.create_node("function", "e");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(a, b, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(b, e, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(a, c, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(c, d, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(d, e, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(a, e, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(a, e).unwrap();
        assert_eq!(rp.length(), 1);
    }

    #[test]
    fn test_find_shortest_path_names() {
        let graph = Graph::new();

        let n1 = graph.create_node("function", "main");
        let n2 = graph.create_node("function", "helper");
        let n3 = graph.create_node("function", "compute");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(n1, n2, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(n2, n3, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(n1, n3).unwrap();
        let names: Vec<String> = rp.base.iter()
            .filter_map(|&id| graph.get_node(id).map(|n| n.name.clone()))
            .collect();
        assert_eq!(names, vec!["main".to_string(), "helper".to_string(), "compute".to_string()]);
    }

    #[test]
    fn test_cycle_detection() {
        let graph = Graph::new();

        let a = graph.create_node("function", "a");
        let b = graph.create_node("function", "b");
        let c = graph.create_node("function", "c");
        let d = graph.create_node("function", "d");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(a, b, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(b, c, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(c, b, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(c, d, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(a, d).unwrap();
        assert_eq!(rp.base, vec![a, b, c, d]);
        assert!(!rp.cycles.is_empty(), "Should detect cycle at b or c");

        let cycles_through_b: Vec<_> = rp.cycles_through(b);
        assert!(!cycles_through_b.is_empty(), "Should find cycle through b");
    }

    #[test]
    fn test_rich_path_with_node_visits() {
        let graph = Graph::new();

        let a = graph.create_node("function", "a");
        let b = graph.create_node("function", "b");
        let c = graph.create_node("function", "c");
        let d = graph.create_node("function", "d");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(a, b, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(b, c, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(c, b, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(c, d, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(a, d).unwrap();

        assert_eq!(rp.node_visits_in_base(b), 1);

        let extended = rp.with_node_visits(&[(b, 3)]);
        assert!(extended.is_some());
        let ext = extended.unwrap();
        let b_count = ext.iter().filter(|&&n| n == b).count();
        assert!(b_count >= 3, "Extended path should visit b at least 3 times, got {}", b_count);
    }

    #[test]
    fn test_rich_path_format() {
        let graph = Graph::new();

        let a = graph.create_node("function", "a");
        let b = graph.create_node("function", "b");
        let c = graph.create_node("function", "c");

        let prov = Provenance::new("test", "1.0", "test");
        graph.create_edge(a, b, Relation::calls(), Confidence::Must, prov.clone());
        graph.create_edge(b, c, Relation::calls(), Confidence::Must, prov);

        let rp = graph.find_shortest_path(a, c).unwrap();

        let short = rp.format_short(&graph);
        assert!(short.contains("a"), "format_short should contain 'a', got: {}", short);
        assert!(short.contains("c"), "format_short should contain 'c', got: {}", short);
    }
}
