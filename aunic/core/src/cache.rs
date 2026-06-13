use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, params};
use serde::{Serialize, Deserialize};

use crate::graph::{Graph, NodeId, EdgeId, NodeType, Relation, Confidence, Provenance};

// ── Task Input Abstraction ──

/// Abstract description of a task's input sources.
///
/// Supports single file, multiple files, directory, raw content, or
/// content-addressable references to upstream task outputs.
/// Provides a content hash for incremental cache checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TaskInput {
    /// No input (e.g., a linker that reads from the graph)
    None,
    /// Single file path
    File(String),
    /// Multiple file paths
    Files(Vec<String>),
    /// Directory path (all files under it)
    Directory(String),
    /// Raw content with a label
    Raw { label: String, content: String },
    /// Multiple raw content entries
    RawEntries(Vec<(String, String)>),
    /// Content-addressable input: combines a base input with hashes of upstream task outputs.
    /// This makes dependent tasks automatically invalidate when any upstream output changes.
    WithUpstream {
        base: Box<TaskInput>,
        /// (executor_name, task_name, output_hash) for each upstream dependency
        upstream: Vec<UpstreamRef>,
    },
}

/// Reference to an upstream task's output, used for content-addressable caching.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamRef {
    pub executor_name: String,
    pub task_name: String,
    /// Hash of the upstream task's output (nodes + edges)
    pub output_hash: String,
}

impl TaskInput {
    /// Compute a content hash over all inputs.
    /// Returns a hex string that changes when any input content changes.
    pub fn content_hash(&self) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();

        match self {
            TaskInput::None => {
                "none".hash(&mut hasher);
            }
            TaskInput::File(path) => {
                "file".hash(&mut hasher);
                path.hash(&mut hasher);
                if let Ok(content) = std::fs::read_to_string(path) {
                    content.hash(&mut hasher);
                }
            }
            TaskInput::Files(paths) => {
                "files".hash(&mut hasher);
                let mut sorted = paths.clone();
                sorted.sort();
                for path in &sorted {
                    path.hash(&mut hasher);
                    if let Ok(content) = std::fs::read_to_string(path) {
                        content.hash(&mut hasher);
                    }
                }
            }
            TaskInput::Directory(dir) => {
                "dir".hash(&mut hasher);
                dir.hash(&mut hasher);
                if let Ok(entries) = collect_files_sorted(dir) {
                    for path in &entries {
                        path.hash(&mut hasher);
                        if let Ok(content) = std::fs::read_to_string(path) {
                            content.hash(&mut hasher);
                        }
                    }
                }
            }
            TaskInput::Raw { label, content } => {
                "raw".hash(&mut hasher);
                label.hash(&mut hasher);
                content.hash(&mut hasher);
            }
            TaskInput::RawEntries(entries) => {
                "raw_entries".hash(&mut hasher);
                let mut sorted = entries.clone();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                for (label, content) in &sorted {
                    label.hash(&mut hasher);
                    content.hash(&mut hasher);
                }
            }
            TaskInput::WithUpstream { base, upstream } => {
                "with_upstream".hash(&mut hasher);
                // Hash the base input first
                base.content_hash().hash(&mut hasher);
                // Then hash upstream refs in sorted order for determinism
                let mut sorted_upstream = upstream.clone();
                sorted_upstream.sort_by(|a, b| {
                    a.executor_name.cmp(&b.executor_name)
                        .then(a.task_name.cmp(&b.task_name))
                });
                for uref in &sorted_upstream {
                    uref.executor_name.hash(&mut hasher);
                    uref.task_name.hash(&mut hasher);
                    uref.output_hash.hash(&mut hasher);
                }
            }
        }

        format!("{:016x}", hasher.finish())
    }

    /// A human-readable description of the input.
    pub fn description(&self) -> String {
        match self {
            TaskInput::None => "<none>".to_string(),
            TaskInput::File(p) => p.clone(),
            TaskInput::Files(ps) => format!("{} files", ps.len()),
            TaskInput::Directory(d) => format!("dir:{}", d),
            TaskInput::Raw { label, .. } => format!("raw:{}", label),
            TaskInput::RawEntries(entries) => format!("{} raw entries", entries.len()),
            TaskInput::WithUpstream { base, upstream } => {
                let base_desc = base.description();
                let up_desc: Vec<String> = upstream.iter()
                    .map(|u| format!("{}:{}", u.executor_name, u.task_name))
                    .collect();
                format!("{} + upstream[{}]", base_desc, up_desc.join(","))
            }
        }
    }

    /// Construct from a single source string (backward compatible).
    pub fn from_source(source: &str) -> Self {
        if source.is_empty() {
            TaskInput::None
        } else {
            TaskInput::File(source.to_string())
        }
    }

    /// Wrap this input with upstream task output hashes for content-addressable caching.
    pub fn with_upstream(self, upstream: Vec<UpstreamRef>) -> Self {
        if upstream.is_empty() {
            self
        } else {
            TaskInput::WithUpstream {
                base: Box::new(self),
                upstream,
            }
        }
    }
}

/// Collect all files under a directory, sorted deterministically.
fn collect_files_sorted(dir: &str) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    fn walk(dir: &Path, files: &mut Vec<String>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                walk(&path, files)?;
            } else if path.is_file() {
                files.push(path.to_string_lossy().to_string());
            }
        }
        Ok(())
    }
    walk(Path::new(dir), &mut files).map_err(|e| e.to_string())?;
    files.sort();
    Ok(files)
}

// ── Task Config Abstraction ──

/// Complete description of a task's identity and configuration.
///
/// Includes executor name, task name, tool type, and arbitrary key-value params.
/// All fields contribute to `config_hash()`, so any change invalidates the cache.
///
/// For interactive tasks (that may dynamically enable other task configurations),
/// set `interactive = true` and list the tasks in `dynamically_enables`.
/// Interactive tasks with circular dynamic dependencies skip incremental validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskConfig {
    /// Name of the executor that runs this task
    pub executor_name: String,
    /// Name of the specific task within the executor
    pub task_name: String,
    /// Tool type (e.g., "external", "jni_linker", "pointsto")
    pub tool_type: String,
    /// Arbitrary key-value configuration pairs (language, params, etc.)
    pub entries: HashMap<String, String>,
    /// Whether this task may dynamically enable other task configurations during execution.
    /// Interactive tasks default to full re-execution (no incremental cache).
    #[serde(default)]
    pub interactive: bool,
    /// List of (executor_name, task_name) pairs that this task may dynamically enable.
    /// Used for circular dependency detection: if A enables B and B enables A,
    /// both skip incremental validation.
    #[serde(default)]
    pub dynamically_enables: Vec<(String, String)>,
}

impl TaskConfig {
    /// Create a new config with the given identity fields.
    pub fn new(executor_name: &str, task_name: &str, tool_type: &str) -> Self {
        Self {
            executor_name: executor_name.to_string(),
            task_name: task_name.to_string(),
            tool_type: tool_type.to_string(),
            entries: HashMap::new(),
            interactive: false,
            dynamically_enables: Vec::new(),
        }
    }

    /// Create from executor/task/tool identity plus language and params.
    pub fn from_parts(
        executor_name: &str,
        task_name: &str,
        tool_type: &str,
        language: &str,
        params: &HashMap<String, String>,
    ) -> Self {
        let mut entries = params.clone();
        if !language.is_empty() {
            entries.insert("language".to_string(), language.to_string());
        }
        Self {
            executor_name: executor_name.to_string(),
            task_name: task_name.to_string(),
            tool_type: tool_type.to_string(),
            entries,
            interactive: false,
            dynamically_enables: Vec::new(),
        }
    }

    /// Add a key-value pair.
    pub fn with(mut self, key: &str, value: &str) -> Self {
        self.entries.insert(key.to_string(), value.to_string());
        self
    }

    /// Mark this task as interactive (may dynamically enable other tasks).
    pub fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Declare which other task configurations this task may dynamically enable.
    pub fn with_dynamically_enables(mut self, enables: Vec<(String, String)>) -> Self {
        self.dynamically_enables = enables;
        self
    }

    /// Compute a deterministic hash of the full config.
    /// Covers executor_name, task_name, tool_type, all entries (sorted by key),
    /// interactive flag, and dynamically_enables.
    pub fn config_hash(&self) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.executor_name.hash(&mut hasher);
        self.task_name.hash(&mut hasher);
        self.tool_type.hash(&mut hasher);
        self.interactive.hash(&mut hasher);
        let mut sorted_keys: Vec<_> = self.entries.keys().collect();
        sorted_keys.sort();
        for k in sorted_keys {
            k.hash(&mut hasher);
            self.entries.get(k).hash(&mut hasher);
        }
        // Hash dynamically_enables in sorted order for determinism
        let mut sorted_enables = self.dynamically_enables.clone();
        sorted_enables.sort();
        for (exec, task) in &sorted_enables {
            exec.hash(&mut hasher);
            task.hash(&mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }

    /// Serialize entries to JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.entries).unwrap_or_else(|_| "{}".to_string())
    }

    /// Deserialize entries from JSON (identity fields must be set separately).
    pub fn entries_from_json(json: &str) -> HashMap<String, String> {
        serde_json::from_str(json).unwrap_or_default()
    }
}

// ── Circular Dependency Detection ──

/// Detect which tasks are involved in circular dynamic dependencies.
///
/// Given a list of (executor_name, task_name, dynamically_enables) tuples,
/// returns the set of (executor_name, task_name) pairs that participate in
/// any cycle in the "dynamically enables" graph.
///
/// Tasks in cycles cannot use incremental caching because their outputs
/// may depend on each other in unpredictable ways.
pub fn detect_circular_dynamic_deps(
    tasks: &[(String, String, Vec<(String, String)>)],
) -> std::collections::HashSet<(String, String)> {
    let mut in_cycle = std::collections::HashSet::new();

    // Build adjacency list: task -> tasks it dynamically enables
    let mut adj: HashMap<(String, String), Vec<(String, String)>> = HashMap::new();
    for (exec, task, enables) in tasks {
        let key = (exec.clone(), task.clone());
        adj.entry(key.clone()).or_default().extend(enables.iter().cloned());
    }

    // For each task, do DFS to find cycles back to itself
    let all_keys: Vec<_> = adj.keys().cloned().collect();
    for start in &all_keys {
        let mut visited = std::collections::HashSet::new();
        let mut stack = vec![];
        if dfs_cycle(start, start, &adj, &mut visited, &mut stack) {
            for node in stack {
                in_cycle.insert(node);
            }
        }
    }

    in_cycle
}

fn dfs_cycle(
    current: &(String, String),
    start: &(String, String),
    adj: &HashMap<(String, String), Vec<(String, String)>>,
    visited: &mut std::collections::HashSet<(String, String)>,
    path: &mut Vec<(String, String)>,
) -> bool {
    if visited.contains(current) {
        return current == start && !path.is_empty();
    }
    visited.insert(current.clone());
    path.push(current.clone());

    if let Some(neighbors) = adj.get(current) {
        for next in neighbors {
            if next == start && path.len() > 1 {
                // Found cycle back to start
                return true;
            }
            if dfs_cycle(next, start, adj, visited, path) {
                return true;
            }
        }
    }

    path.pop();
    false
}

/// Compute a hash of a task's output (node names + edge descriptors).
/// Used for content-addressable caching of downstream tasks.
pub fn compute_output_hash(node_names: &[String], edge_descriptors: &[String]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();

    // Sort for determinism
    let mut sorted_nodes = node_names.to_vec();
    sorted_nodes.sort();
    for name in &sorted_nodes {
        name.hash(&mut hasher);
    }

    let mut sorted_edges = edge_descriptors.to_vec();
    sorted_edges.sort();
    for desc in &sorted_edges {
        desc.hash(&mut hasher);
    }

    format!("{:016x}", hasher.finish())
}

/// Persistent cache for graph data with task-level incremental support.
///
/// Schema:
/// - `task_results`: task-level provenance tracking (input + config → node/edge names)
/// - `nodes`: serialized graph nodes
/// - `edges`: serialized graph edges (with provenance)
/// - `meta`: key-value metadata
#[derive(Debug)]
pub struct GraphCache {
    conn: Mutex<Connection>,
    db_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheConfig {
    /// Whether caching is enabled
    pub enabled: bool,
    /// Path to the SQLite database file. Defaults to `.auni/cache.db` relative to workspace.
    pub db_path: Option<String>,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            db_path: None,
        }
    }
}

/// Record of a completed task's results, used for incremental skip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskResultRecord {
    /// Unique key: hash of (input_hash + config_hash)
    pub task_key: String,
    pub executor_name: String,
    pub task_name: String,
    /// Human-readable description of input
    pub input_description: String,
    pub tool_type: String,
    /// Hash of full task config (identity + entries)
    pub config_hash: String,
    /// Hash of input content
    pub input_hash: String,
    /// Serialized Provenance of this task
    pub provenance_json: String,
    /// Serialized task config entries
    pub config_json: String,
    /// Node names produced by this task
    pub node_names: Vec<String>,
    /// Edge descriptions produced by this task: "from_name|to_name|relation"
    pub edge_descriptors: Vec<String>,
    /// Hash of the output (node_names + edge_descriptors), for content-addressable downstream caching
    #[serde(default)]
    pub output_hash: String,
    /// Timestamp when this record was created
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheStats {
    pub task_count: usize,
    pub node_count: usize,
    pub edge_count: usize,
    pub db_path: String,
}

impl GraphCache {
    /// Open or create a cache database at the given path.
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create cache directory {:?}: {}", parent, e))?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| format!("Failed to open cache database {:?}: {}", db_path, e))?;

        let cache = Self {
            conn: Mutex::new(conn),
            db_path: db_path.to_path_buf(),
        };
        cache.init_schema()?;
        Ok(cache)
    }

    /// Open cache with default path `.auni/cache.db` under the given workspace root.
    pub fn open_default(workspace_root: &Path) -> Result<Self, String> {
        let db_path = workspace_root.join(".auni").join("cache.db");
        Self::open(&db_path)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("
            CREATE TABLE IF NOT EXISTS task_results (
                task_key TEXT PRIMARY KEY,
                executor_name TEXT NOT NULL,
                task_name TEXT NOT NULL,
                input_description TEXT NOT NULL DEFAULT '',
                tool_type TEXT NOT NULL DEFAULT '',
                config_hash TEXT NOT NULL DEFAULT '',
                input_hash TEXT NOT NULL DEFAULT '',
                provenance_json TEXT NOT NULL DEFAULT '{}',
                config_json TEXT NOT NULL DEFAULT '{}',
                node_names TEXT NOT NULL DEFAULT '[]',
                edge_descriptors TEXT NOT NULL DEFAULT '[]',
                output_hash TEXT NOT NULL DEFAULT '',
                timestamp INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_task_executor ON task_results(executor_name);
            CREATE INDEX IF NOT EXISTS idx_task_input_config ON task_results(input_hash, config_hash);

            CREATE TABLE IF NOT EXISTS nodes (
                id INTEGER PRIMARY KEY,
                node_type TEXT NOT NULL,
                name TEXT NOT NULL UNIQUE,
                source_location TEXT,
                binary_offset INTEGER,
                attributes TEXT NOT NULL DEFAULT '{}',
                provenance_json TEXT NOT NULL DEFAULT '{}'
            );

            CREATE TABLE IF NOT EXISTS edges (
                id INTEGER PRIMARY KEY,
                from_name TEXT NOT NULL,
                to_name TEXT NOT NULL,
                relation TEXT NOT NULL,
                confidence TEXT NOT NULL,
                provenance_json TEXT NOT NULL DEFAULT '{}',
                attributes TEXT NOT NULL DEFAULT '{}'
            );

            CREATE INDEX IF NOT EXISTS idx_nodes_name ON nodes(name);
            CREATE INDEX IF NOT EXISTS idx_nodes_type ON nodes(node_type);
            CREATE INDEX IF NOT EXISTS idx_edges_from ON edges(from_name);
            CREATE INDEX IF NOT EXISTS idx_edges_to ON edges(to_name);
            CREATE INDEX IF NOT EXISTS idx_edges_relation ON edges(relation);

            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
        ").map_err(|e| format!("Failed to init cache schema: {}", e))?;
        Ok(())
    }

    // ── Task key computation ──

    /// Compute a task key from input hash and config hash.
    /// This uniquely identifies a task invocation by its content + configuration.
    pub fn compute_task_key(input_hash: &str, config_hash: &str) -> String {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        input_hash.hash(&mut hasher);
        config_hash.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    // ── Task-level cache check ──

    /// Check if a task can be skipped (incremental cache hit).
    /// Only requires `TaskInput` and `TaskConfig` — all identity info is in the config.
    /// Returns the cached `TaskResultRecord` on hit, `None` on miss.
    pub fn check_task_cache(
        &self,
        input: &TaskInput,
        config: &TaskConfig,
    ) -> Option<TaskResultRecord> {
        let input_hash = input.content_hash();
        let config_hash = config.config_hash();
        let task_key = Self::compute_task_key(&input_hash, &config_hash);

        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return None,
        };

        Self::query_record_by_key(&conn, &task_key)
    }

    /// Fast match: find cached results by input_hash + config_hash directly.
    /// Uses the composite index `(input_hash, config_hash)` for O(1) lookup.
    /// Returns all matching records (typically 0 or 1).
    pub fn find_matching(
        &self,
        input: &TaskInput,
        config: &TaskConfig,
    ) -> Vec<TaskResultRecord> {
        let input_hash = input.content_hash();
        let config_hash = config.config_hash();

        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        };

        let mut stmt = match conn.prepare(
            "SELECT task_key, executor_name, task_name, input_description, tool_type, config_hash, \
             input_hash, provenance_json, config_json, node_names, edge_descriptors, output_hash, timestamp \
             FROM task_results WHERE input_hash = ?1 AND config_hash = ?2"
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };

        let rows = stmt.query_map(params![input_hash, config_hash], |row| {
            Self::row_to_record(row)
        });

        match rows {
            Ok(r) => r.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Check cache and return result in one call. Convenience wrapper.
    /// Returns `Some(record)` if a matching result exists with the same input content.
    pub fn lookup(
        &self,
        input: &TaskInput,
        config: &TaskConfig,
    ) -> Option<TaskResultRecord> {
        let matches = self.find_matching(input, config);
        matches.into_iter().next()
    }

    /// Record a completed task's results.
    /// Takes `TaskInput` + `TaskConfig` + output data.
    pub fn record_task_result(
        &self,
        input: &TaskInput,
        config: &TaskConfig,
        provenance: &Provenance,
        node_names: Vec<String>,
        edge_descriptors: Vec<String>,
    ) -> Result<(), String> {
        let input_hash = input.content_hash();
        let config_hash = config.config_hash();
        let task_key = Self::compute_task_key(&input_hash, &config_hash);
        let output_hash = compute_output_hash(&node_names, &edge_descriptors);

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let node_names_json = serde_json::to_string(&node_names).unwrap_or_else(|_| "[]".to_string());
        let edge_descriptors_json = serde_json::to_string(&edge_descriptors).unwrap_or_else(|_| "[]".to_string());
        let provenance_json = serde_json::to_string(provenance).unwrap_or_else(|_| "{}".to_string());
        let config_json = config.to_json();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        conn.execute(
            "INSERT OR REPLACE INTO task_results \
             (task_key, executor_name, task_name, input_description, tool_type, config_hash, input_hash, \
              provenance_json, config_json, node_names, edge_descriptors, output_hash, timestamp) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                task_key,
                config.executor_name,
                config.task_name,
                input.description(),
                config.tool_type,
                config_hash,
                input_hash,
                provenance_json,
                config_json,
                node_names_json,
                edge_descriptors_json,
                output_hash,
                timestamp as i64,
            ],
        ).map_err(|e| format!("Failed to record task result: {}", e))?;
        Ok(())
    }

    /// Record a task result from a pre-built `TaskResultRecord` (for migration/testing).
    pub fn record_raw(&self, record: &TaskResultRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let node_names_json = serde_json::to_string(&record.node_names).unwrap_or_else(|_| "[]".to_string());
        let edge_descriptors_json = serde_json::to_string(&record.edge_descriptors).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT OR REPLACE INTO task_results \
             (task_key, executor_name, task_name, input_description, tool_type, config_hash, input_hash, \
              provenance_json, config_json, node_names, edge_descriptors, output_hash, timestamp) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                record.task_key,
                record.executor_name,
                record.task_name,
                record.input_description,
                record.tool_type,
                record.config_hash,
                record.input_hash,
                record.provenance_json,
                record.config_json,
                node_names_json,
                edge_descriptors_json,
                record.output_hash,
                record.timestamp as i64,
            ],
        ).map_err(|e| format!("Failed to record task result: {}", e))?;
        Ok(())
    }

    /// Load cached task results (nodes and edges) into the graph.
    /// Returns (nodes_added, edges_added).
    pub fn load_task_results(
        &self,
        record: &TaskResultRecord,
        blackboard: &crate::orchestrator::GlobalBlackboard,
    ) -> (usize, usize) {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return (0, 0),
        };

        let provenance: Provenance = serde_json::from_str(&record.provenance_json)
            .unwrap_or_else(|_| Provenance::new(&record.executor_name, "", "cache"));

        // Collect all node specs first
        let mut node_specs = Vec::new();
        for node_name in &record.node_names {
            if blackboard.node_name_to_id(node_name).is_some() {
                continue;
            }

            let result = conn.query_row(
                "SELECT node_type, attributes, provenance_json FROM nodes WHERE name = ?1",
                params![node_name],
                |row| {
                    let node_type: String = row.get(0)?;
                    let attrs_str: String = row.get(1)?;
                    let prov_str: String = row.get(2)?;
                    Ok((node_type, attrs_str, prov_str))
                },
            );

            if let Ok((node_type, attrs_str, _prov_str)) = result {
                node_specs.push(crate::orchestrator::NodeSpec {
                    name: node_name.clone(),
                    node_type: NodeType::new(&node_type),
                    attributes: serde_json::from_str(&attrs_str).unwrap_or_default(),
                    source_location: None,
                });
            }
        }

        // Collect all edge specs
        let mut edge_specs = Vec::new();
        for desc in &record.edge_descriptors {
            let parts: Vec<&str> = desc.splitn(3, '|').collect();
            if parts.len() != 3 {
                continue;
            }
            let from_name = parts[0];
            let to_name = parts[1];
            let relation = parts[2];

            let from_id = match blackboard.node_name_to_id(from_name) {
                Some(id) => id,
                None => continue,
            };
            let to_id = match blackboard.node_name_to_id(to_name) {
                Some(id) => id,
                None => continue,
            };

            if blackboard.graph().has_edge_with_relation(from_id, to_id, &Relation::from_name(relation)) {
                continue;
            }

            let result = conn.query_row(
                "SELECT confidence, provenance_json, attributes FROM edges \
                 WHERE from_name = ?1 AND to_name = ?2 AND relation = ?3",
                params![from_name, to_name, relation],
                |row| {
                    let confidence: String = row.get(0)?;
                    let prov_str: String = row.get(1)?;
                    let attrs_str: String = row.get(2)?;
                    Ok((confidence, prov_str, attrs_str))
                },
            );

            if let Ok((conf_str, prov_str, attrs_str)) = result {
                let confidence = match conf_str.as_str() {
                    "accurate" => Confidence::Accurate,
                    "must" => Confidence::Must,
                    "may" => Confidence::May,
                    "mustnot" | "must_not" => Confidence::MustNot,
                    "probably" => Confidence::Probably,
                    _ => Confidence::May,
                };
                let edge_prov: Provenance = serde_json::from_str(&prov_str)
                    .unwrap_or_else(|_| provenance.clone());
                let attrs: HashMap<String, String> = serde_json::from_str(&attrs_str)
                    .unwrap_or_default();

                edge_specs.push(crate::orchestrator::EdgeSpec {
                    from_name: from_name.to_string(),
                    to_name: to_name.to_string(),
                    relation: Relation::from_name(relation),
                    confidence,
                    provenance: edge_prov,
                    attributes: attrs,
                });
            }
        }

        // Single batch merge for all nodes and edges
        let (nodes_added, edges_added) = blackboard.merge_batch(node_specs, edge_specs);
        (nodes_added, edges_added)
    }

    /// Invalidate all task results for a given executor.
    pub fn invalidate_executor(&self, executor_name: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM task_results WHERE executor_name = ?1",
            params![executor_name],
        ).map_err(|e| format!("Failed to invalidate executor: {}", e))?;
        Ok(())
    }

    // ── Graph persistence ──

    /// Save the entire graph to cache, replacing any previous node/edge data.
    pub fn save_graph(&self, graph: &Graph) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        let tx = conn.unchecked_transaction()
            .map_err(|e| format!("Failed to begin transaction: {}", e))?;

        tx.execute("DELETE FROM edges", []).map_err(|e| format!("Failed to clear edges: {}", e))?;
        tx.execute("DELETE FROM nodes", []).map_err(|e| format!("Failed to clear nodes: {}", e))?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO nodes (id, node_type, name, source_location, binary_offset, attributes, provenance_json) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
            ).map_err(|e| format!("Failed to prepare node insert: {}", e))?;

            for node in graph.all_nodes() {
                let loc_str = node.source_location.as_ref().map(|_| "stored");
                let attrs_json = serde_json::to_string(&node.attributes).unwrap_or_else(|_| "{}".to_string());
                let prov_json = node.attributes.get("provenance")
                    .map(|s| s.clone())
                    .unwrap_or_else(|| "{}".to_string());
                stmt.execute(params![
                    node.id.0 as i64,
                    node.node_type.as_str(),
                    node.name,
                    loc_str,
                    node.binary_offset.map(|o| o as i64),
                    attrs_json,
                    prov_json,
                ]).map_err(|e| format!("Failed to insert node: {}", e))?;
            }
        }

        {
            let mut stmt = tx.prepare(
                "INSERT INTO edges (id, from_name, to_name, relation, confidence, provenance_json, attributes) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
            ).map_err(|e| format!("Failed to prepare edge insert: {}", e))?;

            for (edge_id, edge) in graph.all_edges_with_ids() {
                let from_name = graph.get_node(edge.from).map(|n| n.name.clone()).unwrap_or_default();
                let to_name = graph.get_node(edge.to).map(|n| n.name.clone()).unwrap_or_default();
                let prov_json = serde_json::to_string(&edge.provenance).unwrap_or_else(|_| "{}".to_string());
                let attrs_json = serde_json::to_string(&edge.attributes).unwrap_or_else(|_| "{}".to_string());
                stmt.execute(params![
                    edge_id.0 as i64,
                    from_name,
                    to_name,
                    edge.relation.as_str(),
                    format!("{:?}", edge.confidence).to_lowercase(),
                    prov_json,
                    attrs_json,
                ]).map_err(|e| format!("Failed to insert edge: {}", e))?;
            }
        }

        tx.commit().map_err(|e| format!("Failed to commit transaction: {}", e))?;
        Ok(())
    }

    /// Load graph from cache. Returns a new Graph with restored data.
    pub fn load_graph(&self) -> Result<(Graph, HashMap<String, NodeId>), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let graph = Graph::new();
        let mut name_to_id = HashMap::new();

        {
            let mut stmt = conn.prepare(
                "SELECT id, node_type, name, attributes FROM nodes"
            ).map_err(|e| format!("Failed to prepare node query: {}", e))?;

            let rows = stmt.query_map([], |row| {
                let _id: i64 = row.get(0)?;
                let node_type: String = row.get(1)?;
                let name: String = row.get(2)?;
                let attrs_str: String = row.get(3)?;
                Ok((node_type, name, attrs_str))
            }).map_err(|e| format!("Failed to query nodes: {}", e))?;

            for row in rows {
                let (node_type, name, attrs_str) = row.map_err(|e| format!("Failed to read node: {}", e))?;
                let node_id = graph.create_node(NodeType::new(&node_type), &name);
                if let Ok(attrs) = serde_json::from_str::<HashMap<String, String>>(&attrs_str) {
                    if let Some(mut node) = graph.get_node(node_id) {
                        for (k, v) in attrs {
                            node.attributes.insert(k, v);
                        }
                        graph.update_node(node);
                    }
                }
                name_to_id.insert(name, node_id);
            }
        }

        {
            let mut stmt = conn.prepare(
                "SELECT from_name, to_name, relation, confidence, provenance_json, attributes FROM edges"
            ).map_err(|e| format!("Failed to prepare edge query: {}", e))?;

            let rows = stmt.query_map([], |row| {
                let from_name: String = row.get(0)?;
                let to_name: String = row.get(1)?;
                let relation: String = row.get(2)?;
                let confidence: String = row.get(3)?;
                let prov_str: String = row.get(4)?;
                let attrs_str: String = row.get(5)?;
                Ok((from_name, to_name, relation, confidence, prov_str, attrs_str))
            }).map_err(|e| format!("Failed to query edges: {}", e))?;

            for row in rows {
                let (from_name, to_name, relation, confidence_str, prov_str, attrs_str) = row.map_err(|e| format!("Failed to read edge: {}", e))?;

                let from_nid = match name_to_id.get(&from_name) {
                    Some(id) => *id,
                    None => continue,
                };
                let to_nid = match name_to_id.get(&to_name) {
                    Some(id) => *id,
                    None => continue,
                };

                let confidence = match confidence_str.as_str() {
                    "accurate" => Confidence::Accurate,
                    "must" => Confidence::Must,
                    "may" => Confidence::May,
                    "mustnot" | "must_not" => Confidence::MustNot,
                    "probably" => Confidence::Probably,
                    _ => Confidence::May,
                };

                let provenance: Provenance = serde_json::from_str(&prov_str)
                    .unwrap_or_else(|_| Provenance::new("cache", "", "restored"));

                let attrs: HashMap<String, String> = serde_json::from_str(&attrs_str)
                    .unwrap_or_default();

                graph.create_edge_with_attributes(
                    from_nid, to_nid,
                    Relation::from_name(&relation),
                    confidence,
                    provenance,
                    attrs,
                );
            }
        }

        Ok((graph, name_to_id))
    }

    /// Get cache statistics.
    pub fn stats(&self) -> Result<CacheStats, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let task_count: i64 = conn.query_row("SELECT COUNT(*) FROM task_results", [], |row| row.get(0)).unwrap_or(0);
        let node_count: i64 = conn.query_row("SELECT COUNT(*) FROM nodes", [], |row| row.get(0)).unwrap_or(0);
        let edge_count: i64 = conn.query_row("SELECT COUNT(*) FROM edges", [], |row| row.get(0)).unwrap_or(0);
        Ok(CacheStats {
            task_count: task_count as usize,
            node_count: node_count as usize,
            edge_count: edge_count as usize,
            db_path: self.db_path.display().to_string(),
        })
    }

    /// Get all task result records.
    pub fn get_task_results(&self) -> Vec<TaskResultRecord> {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        };
        let mut stmt = match conn.prepare(
            "SELECT task_key, executor_name, task_name, input_description, tool_type, config_hash, \
             input_hash, provenance_json, config_json, node_names, edge_descriptors, output_hash, timestamp \
             FROM task_results ORDER BY timestamp"
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |row| Self::row_to_record(row));
        match rows {
            Ok(r) => r.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Get the database file path.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    // ── Internal helpers ──

    fn row_to_record(row: &rusqlite::Row) -> rusqlite::Result<TaskResultRecord> {
        let node_names_str: String = row.get(9)?;
        let edge_desc_str: String = row.get(10)?;
        Ok(TaskResultRecord {
            task_key: row.get(0)?,
            executor_name: row.get(1)?,
            task_name: row.get(2)?,
            input_description: row.get(3)?,
            tool_type: row.get(4)?,
            config_hash: row.get(5)?,
            input_hash: row.get(6)?,
            provenance_json: row.get(7)?,
            config_json: row.get(8)?,
            node_names: serde_json::from_str(&node_names_str).unwrap_or_default(),
            edge_descriptors: serde_json::from_str(&edge_desc_str).unwrap_or_default(),
            output_hash: row.get(11)?,
            timestamp: row.get(12)?,
        })
    }

    fn query_record_by_key(conn: &Connection, task_key: &str) -> Option<TaskResultRecord> {
        conn.query_row(
            "SELECT task_key, executor_name, task_name, input_description, tool_type, config_hash, \
             input_hash, provenance_json, config_json, node_names, edge_descriptors, output_hash, timestamp \
             FROM task_results WHERE task_key = ?1",
            params![task_key],
            |row| Self::row_to_record(row),
        ).ok()
    }
}
