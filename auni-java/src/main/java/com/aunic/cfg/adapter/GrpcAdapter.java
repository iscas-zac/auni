package com.aunic.cfg.adapter;

import com.aunic.GraphFragment;
import com.aunic.Node;
import com.aunic.Edge;
import com.aunic.cfg.ir.Graph;
import com.aunic.cfg.ir.GraphNode;
import com.aunic.cfg.ir.GraphEdge;

import java.util.ArrayList;
import java.util.List;

public class GrpcAdapter {

    public static GraphFragment toFragment(Graph graph) {
        List<Node> nodes = new ArrayList<>();
        List<Edge> edges = new ArrayList<>();

        for (GraphNode node : graph.getNodes()) {
            nodes.add(toNode(node));
        }

        for (GraphEdge edge : graph.getEdges()) {
            edges.add(toEdge(edge));
        }

        return GraphFragment.newBuilder()
                .addAllNodes(nodes)
                .addAllEdges(edges)
                .build();
    }

    private static Node toNode(GraphNode graphNode) {
        Node.Builder builder = Node.newBuilder()
                .setId(graphNode.getId())
                .setNodeType(graphNode.getNodeType());

        if (graphNode.getName() != null && !graphNode.getName().isEmpty()) {
            builder.putAttributes("name", graphNode.getName());
        }

        if (graphNode.getSourceFile() != null && !graphNode.getSourceFile().isEmpty()) {
            builder.putAttributes("source", graphNode.getSourceFile());
        }

        if (graphNode.hasLocation()) {
            builder.putAttributes("start_line", String.valueOf(graphNode.getStartLine()));
            builder.putAttributes("start_column", String.valueOf(graphNode.getStartColumn()));
            builder.putAttributes("end_line", String.valueOf(graphNode.getEndLine()));
            builder.putAttributes("end_column", String.valueOf(graphNode.getEndColumn()));
        }

        for (java.util.Map.Entry<String, String> attr : graphNode.getAttributes().entrySet()) {
            builder.putAttributes(attr.getKey(), attr.getValue());
        }

        return builder.build();
    }

    private static Edge toEdge(GraphEdge graphEdge) {
        Edge.Builder builder = Edge.newBuilder()
                .setFrom(graphEdge.getFrom())
                .setTo(graphEdge.getTo())
                .setRelation(graphEdge.getRelation())
                .setConfidence(graphEdge.getConfidence());

        for (java.util.Map.Entry<String, String> attr : graphEdge.getAttributes().entrySet()) {
            builder.putAttributes(attr.getKey(), attr.getValue());
        }

        return builder.build();
    }
}