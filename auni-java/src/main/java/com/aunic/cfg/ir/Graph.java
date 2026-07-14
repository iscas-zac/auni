package com.aunic.cfg.ir;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

public class Graph {
    private List<GraphNode> nodes;
    private List<GraphEdge> edges;
    private long nextId;
    private Map<String, Long> funcSignatureToId;
    private Map<String, Long> externalCallTargetToId;

    public Graph() {
        this.nodes = new ArrayList<>();
        this.edges = new ArrayList<>();
        this.nextId = 0;
        this.funcSignatureToId = new HashMap<>();
        this.externalCallTargetToId = new HashMap<>();
    }

    private long allocateId() {
        return nextId++;
    }

    public GraphNode addNode(String nodeType, String name) {
        long id = allocateId();
        GraphNode node = new GraphNode(id, nodeType, name);
        nodes.add(node);
        return node;
    }

    public GraphEdge addEdge(long from, long to, String relation, String confidence) {
        GraphEdge edge = new GraphEdge(from, to, relation, confidence);
        edges.add(edge);
        return edge;
    }

    public List<GraphNode> getNodes() {
        return nodes;
    }

    public List<GraphEdge> getEdges() {
        return edges;
    }

    public int getNodeCount() {
        return nodes.size();
    }

    public int getEdgeCount() {
        return edges.size();
    }

    public Long getFuncSignatureId(String signature) {
        return funcSignatureToId.get(signature);
    }

    public void putFuncSignatureId(String signature, long id) {
        funcSignatureToId.put(signature, id);
    }

    public GraphNode getOrCreateFunctionNode(String signature, String name) {
        Long existingId = funcSignatureToId.get(signature);
        if (existingId != null) {
            for (GraphNode node : nodes) {
                if (node.getId() == existingId) {
                    return node;
                }
            }
        }

        long newId = externalCallTargetToId.computeIfAbsent(signature, k -> allocateId());
        
        if (existingId == null) {
            funcSignatureToId.put(signature, newId);
            GraphNode node = new GraphNode(newId, "function", name);
            nodes.add(node);
            return node;
        }
        
        for (GraphNode node : nodes) {
            if (node.getId() == newId) {
                return node;
            }
        }
        
        GraphNode node = new GraphNode(newId, "function", name);
        nodes.add(node);
        return node;
    }
}