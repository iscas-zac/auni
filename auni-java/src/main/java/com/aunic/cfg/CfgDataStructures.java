package com.aunic.cfg;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public class CfgDataStructures {

    public static class Location {
        public int line;
        public int column;
        public int offset;

        public Location(int line, int column, int offset) {
            this.line = line;
            this.column = column;
            this.offset = offset;
        }
    }

    public static class VarInfo {
        public String name;
        public String type;
        public int startLine = -1, startColumn = -1;
        public int endLine = -1, endColumn = -1;
    }

    public static class FunctionCfgInfo {
        public String name;
        public String signature;
        public String returnType;
        public List<String[]> parameters = new ArrayList<>();
        public List<int[]> parameterSpans = new ArrayList<>();
        public List<VarInfo> localVars = new ArrayList<>();
        public List<String> calls = new ArrayList<>();
        public String sourceFile;
        public boolean isMethod;
        public String className;
        public boolean isNative = false;
        public int startLine = -1;
        public int startColumn = -1;
        public int endLine = -1;
        public int endColumn = -1;
        public int nameStartLine = -1;
        public int nameStartColumn = -1;
        public int nameEndLine = -1;
        public int nameEndColumn = -1;
        public Map<String, String> localMethodSigs = new LinkedHashMap<>();
        public com.github.javaparser.ast.body.MethodDeclaration methodNode;
        public List<AnnotationInfo> annotations = new ArrayList<>();
    }

    public static class AnnotationInfo {
        public String name;
        public Map<String, String> attributes = new LinkedHashMap<>();

        public AnnotationInfo(String name) {
            this.name = name;
        }
    }
}
