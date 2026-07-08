package com.aunic.cfg;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public class CfgDataStructures {

    public static final Map<Long, Long> newInstrForAssign = new LinkedHashMap<>();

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

    public static class InstructionInfo {
        public long id;
        public String kind;
        public String text;
        public Location start;
        public Location end;
        public boolean hasLocation;
        public String assignedVar = "";
        public String callTarget = "";
        public List<String> callArgs = new ArrayList<>();
        public List<String> usedVars = new ArrayList<>();
        public String newType = "";
        public Map<String, String> attributes = new LinkedHashMap<>();
    }

    public static class VarInfo {
        public String name;
        public String type;
        public int startLine = -1, startColumn = -1;
        public int endLine = -1, endColumn = -1;
        public long definingInstrId = 0;
    }

    public static class BasicBlockInfo {
        public long id;
        public String label;
        public List<InstructionInfo> instructions = new ArrayList<>();
        public String terminatorType = "";
        public String terminatorCondition = "";
        public long terminatorTrueBB = 0;
        public long terminatorFalseBB = 0;
        public long terminatorJumpTarget = 0;
        public Map<String, String> attributes = new LinkedHashMap<>();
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
        public long entryBB;
        public int startLine = -1;
        public int startColumn = -1;
        public int endLine = -1;
        public int endColumn = -1;
        public int nameStartLine = -1;
        public int nameStartColumn = -1;
        public int nameEndLine = -1;
        public int nameEndColumn = -1;
        public boolean isNative = false;
        public List<BasicBlockInfo> blocks = new ArrayList<>();
        public List<AnnotationInfo> annotations = new ArrayList<>();
        public Map<String, String> localMethodSigs = new LinkedHashMap<>();
        public List<String[]> heapObjects = new ArrayList<>();
    }

    public static class AnnotationInfo {
        public String name;
        public Map<String, String> attributes = new LinkedHashMap<>();

        public AnnotationInfo(String name) {
            this.name = name;
        }
    }
}
