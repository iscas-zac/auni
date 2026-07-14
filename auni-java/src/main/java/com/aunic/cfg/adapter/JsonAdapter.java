package com.aunic.cfg.adapter;

import com.aunic.cfg.ir.Graph;
import com.aunic.cfg.ir.GraphNode;
import com.aunic.cfg.ir.GraphEdge;
import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;

import java.util.ArrayList;
import java.util.List;

public class JsonAdapter {

    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

    public static String toJson(Graph graph) {
        JsonObject root = new JsonObject();

        JsonArray nodesArray = new JsonArray();
        for (GraphNode node : graph.getNodes()) {
            nodesArray.add(toJsonNode(node));
        }
        root.add("nodes", nodesArray);

        JsonArray edgesArray = new JsonArray();
        for (GraphEdge edge : graph.getEdges()) {
            edgesArray.add(toJsonEdge(edge));
        }
        root.add("edges", edgesArray);

        return GSON.toJson(root);
    }

    private static JsonObject toJsonNode(GraphNode graphNode) {
        JsonObject node = new JsonObject();
        node.addProperty("id", graphNode.getId());
        node.addProperty("node_type", graphNode.getNodeType());
        if (graphNode.getName() != null && !graphNode.getName().isEmpty()) {
            node.addProperty("name", graphNode.getName());
        }

        JsonObject attrs = new JsonObject();
        for (java.util.Map.Entry<String, String> attr : graphNode.getAttributes().entrySet()) {
            attrs.addProperty(attr.getKey(), attr.getValue());
        }
        node.add("attributes", attrs);

        return node;
    }

    private static JsonObject toJsonEdge(GraphEdge graphEdge) {
        JsonObject edge = new JsonObject();
        edge.addProperty("from", graphEdge.getFrom());
        edge.addProperty("to", graphEdge.getTo());
        edge.addProperty("relation", graphEdge.getRelation());
        edge.addProperty("confidence", graphEdge.getConfidence());

        JsonObject attrs = new JsonObject();
        for (java.util.Map.Entry<String, String> attr : graphEdge.getAttributes().entrySet()) {
            attrs.addProperty(attr.getKey(), attr.getValue());
        }
        edge.add("attributes", attrs);

        return edge;
    }
}