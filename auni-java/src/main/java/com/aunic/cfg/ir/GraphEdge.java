package com.aunic.cfg.ir;

import java.util.HashMap;
import java.util.Map;

public class GraphEdge {
    private long from;
    private long to;
    private String relation;
    private String confidence;
    private Map<String, String> attributes;

    public GraphEdge(long from, long to, String relation, String confidence) {
        this.from = from;
        this.to = to;
        this.relation = relation;
        this.confidence = confidence;
        this.attributes = new HashMap<>();
    }

    public long getFrom() {
        return from;
    }

    public long getTo() {
        return to;
    }

    public String getRelation() {
        return relation;
    }

    public String getConfidence() {
        return confidence;
    }

    public Map<String, String> getAttributes() {
        return attributes;
    }

    public GraphEdge putAttribute(String key, String value) {
        attributes.put(key, value);
        return this;
    }
}