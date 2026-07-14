package com.aunic.cfg.ir;

import java.util.HashMap;
import java.util.Map;

public class GraphNode {
    private long id;
    private String nodeType;
    private String name;
    private Map<String, String> attributes;
    private String sourceFile;
    private int startLine;
    private int startColumn;
    private int endLine;
    private int endColumn;

    public GraphNode(long id, String nodeType, String name) {
        this.id = id;
        this.nodeType = nodeType;
        this.name = name;
        this.attributes = new HashMap<>();
        this.startLine = -1;
        this.startColumn = -1;
        this.endLine = -1;
        this.endColumn = -1;
    }

    public long getId() {
        return id;
    }

    public String getNodeType() {
        return nodeType;
    }

    public String getName() {
        return name;
    }

    public Map<String, String> getAttributes() {
        return attributes;
    }

    public GraphNode putAttribute(String key, String value) {
        attributes.put(key, value);
        return this;
    }

    public String getSourceFile() {
        return sourceFile;
    }

    public GraphNode setSourceFile(String sourceFile) {
        this.sourceFile = sourceFile;
        return this;
    }

    public int getStartLine() {
        return startLine;
    }

    public GraphNode setStartLine(int startLine) {
        this.startLine = startLine;
        return this;
    }

    public int getStartColumn() {
        return startColumn;
    }

    public GraphNode setStartColumn(int startColumn) {
        this.startColumn = startColumn;
        return this;
    }

    public int getEndLine() {
        return endLine;
    }

    public GraphNode setEndLine(int endLine) {
        this.endLine = endLine;
        return this;
    }

    public int getEndColumn() {
        return endColumn;
    }

    public GraphNode setEndColumn(int endColumn) {
        this.endColumn = endColumn;
        return this;
    }

    public boolean hasLocation() {
        return startLine >= 0;
    }
}