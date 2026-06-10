use std::collections::{HashMap, HashSet};

use aunic::graph::{Graph, NodeId, NodeType, Relation};

#[derive(Debug, Clone)]
pub struct ExpectedAllocSite {
    pub class_name: String,
    pub method_name: String,
    pub method_descriptor: String,
    pub alloc_site_line: i32,
    pub allocated_type: String,
}

#[derive(Debug, Clone)]
pub struct PointsToAnnotation {
    pub source_file: String,
    pub target_method_id: u64,
    pub target_method_name: String,
    pub variable_definition: i32,
    pub parameter_index: i32,
    pub expected_alloc_sites: Vec<ExpectedAllocSite>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PointsToVerificationResult {
    pub annotation: String,
    pub expected: Vec<String>,
    pub computed: Vec<String>,
    pub matched: bool,
    pub details: String,
}

#[derive(Debug, Clone)]
pub struct ComputedPointsTo {
    pub variable_name: String,
    pub var_line: i32,
    pub alloc_line: i32,
}

impl std::fmt::Display for ComputedPointsTo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@L{} -> L{}", self.variable_name, self.var_line, self.alloc_line)
    }
}

#[derive(serde::Deserialize)]
struct AnnotationRaw {
    name: String,
    attributes: HashMap<String, String>,
}

pub struct FlowEdgeRef<'a> {
    pub from: NodeId,
    pub to: NodeId,
    pub confidence: aunic::graph::Confidence,
    pub rule: &'a str,
}

pub fn compute_reachability(
    graph: &Graph,
    flow_edges: &[FlowEdgeRef<'_>],
) -> HashMap<NodeId, Vec<NodeId>> {
    let mut adj: HashMap<NodeId, Vec<NodeId>> = HashMap::new();

    for re in flow_edges {
        adj.entry(re.from).or_default().push(re.to);
    }
    for edge in graph.all_edges() {
        if edge.relation == Relation::flow_to() {
            adj.entry(edge.from).or_default().push(edge.to);
        }
    }

    let param_type = NodeType::new("parameter");
    for node in graph.find_nodes_by_type(&param_type) {
        if let Some(neighbors) = adj.get(&node.id) {
            let name = node.attributes.get("name").cloned().unwrap_or_default();
            log::info!("[Reachability-DBG] param node_id={} name={} has {} FlowTo neighbors", node.id.0, name, neighbors.len());
            for &n in neighbors {
                if let Some(nn) = graph.get_node(n) {
                    let nname = nn.attributes.get("name").cloned().unwrap_or_default();
                    log::info!("[Reachability-DBG]   -> node_id={} name={} type={}", n.0, nname, nn.node_type.as_str());
                }
            }
        }
    }

    let alloc_type = NodeType::new("allocation_site");
    let all_alloc_sites: HashSet<NodeId> = graph
        .find_nodes_by_type(&alloc_type)
        .into_iter()
        .map(|n| n.id)
        .collect();

    let mut reachability: HashMap<NodeId, Vec<NodeId>> = HashMap::new();

    for &start in adj.keys() {
        let mut visited = HashSet::new();
        let mut stack = vec![start];
        while let Some(node) = stack.pop() {
            if !visited.insert(node) {
                continue;
            }
            if let Some(neighbors) = adj.get(&node) {
                for &next in neighbors {
                    if !visited.contains(&next) {
                        stack.push(next);
                    }
                }
            }
        }

        let reachable_allocs: Vec<NodeId> = visited
            .iter()
            .filter(|id| all_alloc_sites.contains(id))
            .copied()
            .collect();

        if !reachable_allocs.is_empty() {
            reachability.insert(start, reachable_allocs);
        }
    }

    for (node_id, alloc_ids) in &reachability {
        if let Some(node) = graph.get_node(*node_id) {
            let name = node.attributes.get("name").cloned().unwrap_or_default();
            let ntype = node.node_type.as_str().to_string();
            log::info!("[Reachability] node_id={} name={} type={} reaches {} alloc sites", node_id.0, name, ntype, alloc_ids.len());
        }
    }

    reachability
}

pub fn build_pointsto_summary(
    graph: &Graph,
    reachability: &HashMap<NodeId, Vec<NodeId>>,
) -> Vec<ComputedPointsTo> {
    let mut summary = Vec::new();
    for (node_id, alloc_ids) in reachability {
        if let Some(node) = graph.get_node(*node_id) {
            let var_name = node.attributes.get("name")
                .cloned()
                .unwrap_or_else(|| {
                    let kind = node.attributes.get("kind").map(|s| s.as_str()).unwrap_or("");
                    let text = node.attributes.get("text").map(|s| s.as_str()).unwrap_or("");
                    super::pointsto_executor::pointsto_helpers::extract_variable_name(text, kind)
                });

            let var_line = super::pointsto_executor::pointsto_helpers::get_line_1indexed(graph, *node_id);

            for &alloc_id in alloc_ids {
                if let Some(alloc_node) = graph.get_node(alloc_id) {
                    let alloc_line = alloc_node.attributes.get("line")
                        .and_then(|l| l.parse::<i32>().ok())
                        .or_else(|| {
                            alloc_node.source_location.as_ref()
                                .map(|loc| loc.range.start.line as i32 + 1)
                        })
                        .unwrap_or(-1);
                    summary.push(ComputedPointsTo {
                        variable_name: var_name.clone(),
                        var_line,
                        alloc_line,
                    });
                }
            }
        }
    }
    summary
}

pub fn extract_annotations_from_graph(graph: &Graph) -> Vec<PointsToAnnotation> {
    let method_type = NodeType::new("method");
    let method_nodes = graph.find_nodes_by_type(&method_type);

    let mut annotations = Vec::new();

    for node in &method_nodes {
        let annotations_str = match node.attributes.get("annotations") {
            Some(s) => s.as_str(),
            None => continue,
        };

        let parsed_anns = match serde_json::from_str::<Vec<AnnotationRaw>>(annotations_str) {
            Ok(a) => a,
            Err(_) => continue,
        };

        let source_file = node.attributes.get("source_file")
            .cloned()
            .unwrap_or_default();

        for ann in &parsed_anns {
            if ann.name != "PointsToSet" {
                continue;
            }

            let var_def = ann.attributes.get("variableDefinition")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(-1);

            let param_idx = ann.attributes.get("parameterIndex")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(-1);

            let expected_sites_str = ann.attributes.get("expectedJavaAllocSites")
                .map(|s| s.as_str())
                .unwrap_or("");

            let alloc_sites = parse_alloc_sites_from_string(expected_sites_str);

            annotations.push(PointsToAnnotation {
                source_file: source_file.clone(),
                target_method_id: node.id.0,
                target_method_name: node.name.clone(),
                variable_definition: var_def,
                parameter_index: param_idx,
                expected_alloc_sites: alloc_sites,
            });
        }
    }

    annotations
}

fn parse_alloc_sites_from_string(s: &str) -> Vec<ExpectedAllocSite> {
    let re = regex::Regex::new(
        r#"JavaMethodContextAllocSite\s*\(\s*cf\s*=\s*(\w+)\.class\s*,\s*methodName\s*=\s*"([^"]+)"\s*,\s*methodDescriptor\s*=\s*"([^"]+)"\s*,\s*allocSiteLinenumber\s*=\s*(\d+)\s*,\s*allocatedType\s*=\s*"([^"]+)"\s*\)"#
    ).unwrap();

    re.captures_iter(s)
        .map(|cap| ExpectedAllocSite {
            class_name: cap[1].to_string(),
            method_name: cap[2].to_string(),
            method_descriptor: cap[3].to_string(),
            alloc_site_line: cap[4].parse::<i32>().unwrap_or(-1),
            allocated_type: cap[5].to_string(),
        })
        .collect()
}

pub fn verify_annotations(
    annotations: &[PointsToAnnotation],
    computed: &[ComputedPointsTo],
) -> Vec<PointsToVerificationResult> {
    let mut results = Vec::new();

    for annotation in annotations {
        let var_computed: Vec<&ComputedPointsTo> = computed.iter()
            .filter(|c| {
                if annotation.variable_definition > 0 {
                    c.var_line == annotation.variable_definition
                } else if annotation.parameter_index >= 0 {
                    c.variable_name.contains(&format!("param{}", annotation.parameter_index))
                } else {
                    true
                }
            })
            .collect();

        let expected_lines: Vec<i32> = annotation.expected_alloc_sites.iter()
            .map(|e| e.alloc_site_line)
            .filter(|&l| l > 0)
            .collect();

        let expected_strs: Vec<String> = annotation.expected_alloc_sites.iter()
            .map(|e| format!("L{}", e.alloc_site_line))
            .collect();

        let computed_strs: Vec<String> = var_computed.iter()
            .map(|c| c.to_string())
            .collect();

        let matched = if expected_lines.is_empty() {
            var_computed.is_empty()
        } else {
            expected_lines.iter().all(|&exp_line| {
                var_computed.iter().any(|c| c.alloc_line == exp_line)
            })
        };

        let matched_count = if expected_lines.is_empty() {
            0
        } else {
            expected_lines.iter().filter(|&&exp_line| {
                var_computed.iter().any(|c| c.alloc_line == exp_line)
            }).count()
        };

        let details = if matched {
            format!("OK: {}/{} expected lines matched", matched_count, expected_lines.len())
        } else {
            format!("MISMATCH: {}/{} expected lines matched", matched_count, expected_lines.len())
        };

        results.push(PointsToVerificationResult {
            annotation: format!("{} (varDef={}, paramIdx={})",
                annotation.target_method_name, annotation.variable_definition, annotation.parameter_index),
            expected: expected_strs,
            computed: computed_strs,
            matched,
            details,
        });
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verify_annotation_match_by_var_line() {
        let annotation = PointsToAnnotation {
            source_file: "test.java".to_string(),
            target_method_id: 1,
            target_method_name: "main".to_string(),
            variable_definition: 26,
            parameter_index: -1,
            expected_alloc_sites: vec![ExpectedAllocSite {
                class_name: "Test".to_string(),
                method_name: "main".to_string(),
                method_descriptor: "(): void".to_string(),
                alloc_site_line: 25,
                allocated_type: "java.lang.String".to_string(),
            }],
        };

        let computed = vec![
            ComputedPointsTo { variable_name: "x".to_string(), var_line: 26, alloc_line: 25 },
            ComputedPointsTo { variable_name: "o".to_string(), var_line: 24, alloc_line: 25 },
        ];
        let results = verify_annotations(&[annotation], &computed);
        assert!(results[0].matched);
        assert_eq!(results[0].computed, vec!["x@L26 -> L25"]);
    }

    #[test]
    fn test_verify_annotation_mismatch_by_var_line() {
        let annotation = PointsToAnnotation {
            source_file: "test.java".to_string(),
            target_method_id: 1,
            target_method_name: "main".to_string(),
            variable_definition: 26,
            parameter_index: -1,
            expected_alloc_sites: vec![ExpectedAllocSite {
                class_name: "Test".to_string(),
                method_name: "main".to_string(),
                method_descriptor: "(): void".to_string(),
                alloc_site_line: 25,
                allocated_type: "java.lang.String".to_string(),
            }],
        };

        let computed = vec![
            ComputedPointsTo { variable_name: "x".to_string(), var_line: 26, alloc_line: 30 },
        ];
        let results = verify_annotations(&[annotation], &computed);
        assert!(!results[0].matched);
    }

    #[test]
    fn test_verify_only_matches_target_variable() {
        let annotation = PointsToAnnotation {
            source_file: "test.java".to_string(),
            target_method_id: 1,
            target_method_name: "main".to_string(),
            variable_definition: 26,
            parameter_index: -1,
            expected_alloc_sites: vec![ExpectedAllocSite {
                class_name: "Test".to_string(),
                method_name: "main".to_string(),
                method_descriptor: "(): void".to_string(),
                alloc_site_line: 25,
                allocated_type: "java.lang.String".to_string(),
            }],
        };

        let computed = vec![
            ComputedPointsTo { variable_name: "x".to_string(), var_line: 26, alloc_line: 25 },
            ComputedPointsTo { variable_name: "o".to_string(), var_line: 24, alloc_line: 25 },
            ComputedPointsTo { variable_name: "y".to_string(), var_line: 30, alloc_line: 99 },
        ];
        let results = verify_annotations(&[annotation], &computed);
        assert!(results[0].matched);
        assert_eq!(results[0].computed.len(), 1);
        assert_eq!(results[0].computed[0], "x@L26 -> L25");
    }
}
