package com.aunic.cfg;

import com.github.javaparser.JavaParser;
import com.github.javaparser.ast.CompilationUnit;
import com.github.javaparser.ast.body.MethodDeclaration;
import com.github.javaparser.ast.body.ClassOrInterfaceDeclaration;

import io.grpc.ManagedChannel;
import io.grpc.ManagedChannelBuilder;
import io.grpc.stub.StreamObserver;

import com.aunic.WorkerMessage;
import com.aunic.OrchestrationMessage;
import com.aunic.WorkerReady;
import com.aunic.TaskCompleted;
import com.aunic.GraphFragment;
import com.aunic.Edge;
import com.aunic.AnalysisOrchestratorGrpc;

import java.io.FileWriter;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.*;
import java.util.concurrent.CountDownLatch;

public class JavaCfgWorker {

    private static final String VERSION = "0.1.0";

    public static void main(String[] args) throws Exception {
        if (args.length < 1) {
            System.err.println("Usage: java-cfg-worker [options] <source_file>");
            System.err.println("Options:");
            System.err.println("  --version              Print version info as JSON and exit");
            System.err.println("  -o <file>              Output JSON file (default: stdout)");
            System.err.println("  --grpc-port=<port>     Send results via gRPC instead of stdout");
            return;
        }

        if ("--version".equals(args[0])) {
            System.out.println("{\"worker_version\":\"" + VERSION + "\",\"engine\":\"javaparser\"}");
            return;
        }

        String outputFile = "";
        String sourceFile = "";
        int grpcPort = 0;

        for (int i = 0; i < args.length; i++) {
            if ("-o".equals(args[i]) && i + 1 < args.length) {
                outputFile = args[++i];
            } else if (args[i].startsWith("--grpc-port=")) {
                grpcPort = Integer.parseInt(args[i].substring("--grpc-port=".length()));
            } else if (!args[i].startsWith("-")) {
                sourceFile = args[i];
            }
        }

        if (sourceFile.isEmpty()) {
            System.err.println("ERROR: No source file specified");
            System.exit(1);
        }

        String sourceContent = new String(Files.readAllBytes(Paths.get(sourceFile)));
        final String finalSourceFile = sourceFile;

        JavaParser parser = new JavaParser();
        CompilationUnit cu = parser.parse(sourceContent).getResult()
                .orElseThrow(() -> new RuntimeException("Failed to parse " + finalSourceFile));

        List<CfgDataStructures.FunctionCfgInfo> functions = parseCompilationUnit(cu, finalSourceFile);

        if (grpcPort > 0) {
            try {
                sendViaGrpc(functions, grpcPort, finalSourceFile);
            } catch (Exception e) {
                System.err.println("gRPC failed: " + e.getClass().getName() + ": " + e.getMessage());
                String json = outputJson(functions);
                System.out.println(json);
            }
        } else {
            String json = outputJson(functions);
            if (outputFile.isEmpty()) {
                System.out.println(json);
            } else {
                try (FileWriter fw = new FileWriter(outputFile)) {
                    fw.write(json);
                    fw.write("\n");
                }
            }
        }
    }

    static List<CfgDataStructures.FunctionCfgInfo> parseCompilationUnit(CompilationUnit cu, String sourceFile) {
        List<CfgDataStructures.FunctionCfgInfo> functions = new ArrayList<>();
        CfgDataStructures.newInstrForAssign.clear();

        cu.findAll(ClassOrInterfaceDeclaration.class).forEach(cls -> {
            String className = cls.getNameAsString();
            String packagePrefix = cu.getPackageDeclaration()
                    .map(pd -> pd.getNameAsString() + ".")
                    .orElse("");
            String fullClassName = packagePrefix + className;

            java.util.Map<String, String> localMethodSigs = new java.util.LinkedHashMap<>();
            cls.findAll(MethodDeclaration.class).forEach(m -> {
                StringBuilder p = new StringBuilder();
                for (int i = 0; i < m.getParameters().size(); i++) {
                    if (i > 0) p.append(",");
                    p.append(m.getParameters().get(i).getType().asString());
                }
                String sig = fullClassName + "." + m.getNameAsString() + "(" + p + "):" + m.getType().asString();
                localMethodSigs.put(m.getNameAsString(), sig);
            });

            cls.findAll(MethodDeclaration.class).forEach(method -> {
                CfgDataStructures.FunctionCfgInfo info = new CfgDataStructures.FunctionCfgInfo();
                info.name = method.getNameAsString();
                info.isMethod = true;
                info.className = className;
                info.sourceFile = sourceFile;
                info.returnType = method.getType().asString();
                info.isNative = method.isNative();
                info.localMethodSigs = new java.util.LinkedHashMap<>(localMethodSigs);

                if (method.getRange().isPresent()) {
                    var range = method.getRange().get();
                    info.startLine = range.begin.line - 1;
                    info.startColumn = range.begin.column - 1;
                    info.endLine = range.end.line - 1;
                    info.endColumn = range.end.column;
                }

                if (method.getName().getRange().isPresent()) {
                    var range = method.getName().getRange().get();
                    info.nameStartLine = range.begin.line - 1;
                    info.nameStartColumn = range.begin.column - 1;
                    info.nameEndLine = range.end.line - 1;
                    info.nameEndColumn = range.end.column;
                }

                method.getParameters().forEach(p -> {
                    info.parameters.add(new String[]{p.getNameAsString(), p.getType().asString()});
                    int[] span = new int[]{-1, -1, -1, -1};
                    if (p.getName().getRange().isPresent()) {
                        var range = p.getName().getRange().get();
                        span[0] = range.begin.line - 1;
                        span[1] = range.begin.column - 1;
                        span[2] = range.end.line - 1;
                        span[3] = range.end.column;
                    }
                    info.parameterSpans.add(span);
                });

                StringBuilder params = new StringBuilder();
                for (int i = 0; i < info.parameters.size(); i++) {
                    if (i > 0) params.append(",");
                    params.append(info.parameters.get(i)[1]);
                }
                info.signature = fullClassName + "." + info.name + "(" + params + "):" + info.returnType;

                CfgUtils.extractMethodCalls(method, info.calls, fullClassName, cls);

                CfgUtils.extractAnnotations(method, info);

                if (method.getBody().isPresent()) {
                    StmtProcessor.buildCfg(method, info);
                }

                functions.add(info);
            });
        });

        return functions;
    }

    private static void sendViaGrpc(List<CfgDataStructures.FunctionCfgInfo> functions, int grpcPort, String sourceFile) throws Exception {
        String target = "127.0.0.1:" + grpcPort;
        ManagedChannel channel = ManagedChannelBuilder.forTarget(target)
                .usePlaintext()
                .build();

        AnalysisOrchestratorGrpc.AnalysisOrchestratorStub stub = AnalysisOrchestratorGrpc.newStub(channel);

        CountDownLatch finishLatch = new CountDownLatch(1);

        StreamObserver<OrchestrationMessage> responseObserver = new StreamObserver<OrchestrationMessage>() {
            @Override
            public void onNext(OrchestrationMessage message) {
            }

            @Override
            public void onError(Throwable t) {
                finishLatch.countDown();
            }

            @Override
            public void onCompleted() {
                finishLatch.countDown();
            }
        };

        StreamObserver<WorkerMessage> requestObserver = stub.connectWorker(responseObserver);

        WorkerMessage readyMsg = WorkerMessage.newBuilder()
                .setWorkerId("java-cfg-worker")
                .setReady(WorkerReady.newBuilder()
                        .setEngineVersion("javaparser-0.1.0")
                        .setMaxConcurrrentTasks(1)
                        .build())
                .build();
        requestObserver.onNext(readyMsg);

        String traceId = "java-" + sourceFile;
        List<com.aunic.Node> nodes = new ArrayList<>();
        List<Edge> edges = new ArrayList<>();

        // TODO: nextGlobalId - 当前使用硬编码大数值避免ID冲突，长期方案应改为：
        // 1. 外部工具不直接分配数字ID，而是发送字符串名称（函数签名等）
        // 2. 由 orchestrator 的 node_name_to_id map 统一处理ID分配
        // 3. CFG内部节点（BB、instruction）使用工具前缀命名空间或由orchestrator分配
        long nextGlobalId = 1000000;

        for (CfgDataStructures.FunctionCfgInfo func : functions) {
            com.aunic.Node.Builder funcNode = com.aunic.Node.newBuilder()
                    .setId(func.signature)
                    .setNodeType("method")
                    .putAttributes("name", func.name)
                    .putAttributes("return_type", func.returnType)
                    .putAttributes("source", func.sourceFile);
            if (func.className != null && !func.className.isEmpty()) {
                funcNode.putAttributes("class", func.className);
            }
            if (func.startLine >= 0) {
                funcNode.putAttributes("start_line", String.valueOf(func.startLine));
                funcNode.putAttributes("start_column", String.valueOf(func.startColumn));
                funcNode.putAttributes("end_line", String.valueOf(func.endLine));
                funcNode.putAttributes("end_column", String.valueOf(func.endColumn));
            }
            if (func.nameStartLine >= 0) {
                funcNode.putAttributes("name_start_line", String.valueOf(func.nameStartLine));
                funcNode.putAttributes("name_start_column", String.valueOf(func.nameStartColumn));
                funcNode.putAttributes("name_end_line", String.valueOf(func.nameEndLine));
                funcNode.putAttributes("name_end_column", String.valueOf(func.nameEndColumn));
            }
            if (func.isNative) {
                funcNode.putAttributes("is_native", "true");
            }
            nodes.add(funcNode.build());

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                com.aunic.Node.Builder paramNode = com.aunic.Node.newBuilder()
                        .setId(String.valueOf(paramId))
                        .setNodeType("parameter")
                        .putAttributes("name", func.parameters.get(pi)[0])
                        .putAttributes("function", func.signature)
                        .putAttributes("index", String.valueOf(pi));
                if (pi < func.parameterSpans.size()) {
                    int[] span = func.parameterSpans.get(pi);
                    if (span[0] >= 0) {
                        paramNode.putAttributes("source", func.sourceFile != null ? func.sourceFile : "")
                                .putAttributes("name_start_line", String.valueOf(span[0]))
                                .putAttributes("name_start_column", String.valueOf(span[1]))
                                .putAttributes("name_end_line", String.valueOf(span[2]))
                                .putAttributes("name_end_column", String.valueOf(span[3]));
                    }
                }
                nodes.add(paramNode.build());
            }

            long cfgEntryId = nextGlobalId++;
            nodes.add(com.aunic.Node.newBuilder()
                    .setId(String.valueOf(cfgEntryId))
                    .setNodeType("cfg_entry")
                    .putAttributes("function", func.signature)
                    .putAttributes("entry_bb", String.valueOf(func.entryBB))
                    .build());

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                com.aunic.Node.Builder bbNode = com.aunic.Node.newBuilder()
                        .setId(String.valueOf(bb.id))
                        .setNodeType("basic_block")
                        .putAttributes("label", bb.label != null ? bb.label : "")
                        .putAttributes("function", func.signature);
                for (Map.Entry<String, String> attr : bb.attributes.entrySet()) {
                    bbNode.putAttributes(attr.getKey(), attr.getValue());
                }
                nodes.add(bbNode.build());

                for (CfgDataStructures.InstructionInfo instr : bb.instructions) {
                    com.aunic.Node.Builder instrNode = com.aunic.Node.newBuilder()
                            .setId(String.valueOf(instr.id))
                            .setNodeType("instruction")
                            .putAttributes("kind", instr.kind != null ? instr.kind : "")
                            .putAttributes("text", instr.text != null ? instr.text : "")
                            .putAttributes("function", func.signature);
                    if (instr.hasLocation) {
                        instrNode.putAttributes("start_line", String.valueOf(instr.start.line));
                        instrNode.putAttributes("start_column", String.valueOf(instr.start.column));
                        instrNode.putAttributes("end_line", String.valueOf(instr.end.line));
                        instrNode.putAttributes("end_column", String.valueOf(instr.end.column));
                    }
                    if (!instr.callTarget.isEmpty()) {
                        instrNode.putAttributes("call_target", instr.callTarget);
                    }
                    if (!instr.newType.isEmpty()) {
                        instrNode.putAttributes("new_type", instr.newType);
                    }
                    if (!instr.assignedVar.isEmpty()) {
                        instrNode.putAttributes("assigned_var", instr.assignedVar);
                    }
                    for (Map.Entry<String, String> attr : instr.attributes.entrySet()) {
                        instrNode.putAttributes(attr.getKey(), attr.getValue());
                    }
                    nodes.add(instrNode.build());
                }
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                com.aunic.Node.Builder varNode = com.aunic.Node.newBuilder()
                        .setId(String.valueOf(varId))
                        .setNodeType("variable")
                        .putAttributes("name", var.name)
                        .putAttributes("type", var.type)
                        .putAttributes("function", func.signature);
                if (var.startLine >= 0) {
                    varNode.putAttributes("start_line", String.valueOf(var.startLine));
                    varNode.putAttributes("start_column", String.valueOf(var.startColumn));
                    varNode.putAttributes("end_line", String.valueOf(var.endLine));
                    varNode.putAttributes("end_column", String.valueOf(var.endColumn));
                }
                nodes.add(varNode.build());
            }

            for (String[] heap : func.heapObjects) {
                com.aunic.Node.Builder heapNode = com.aunic.Node.newBuilder()
                        .setId(heap[0])
                        .setNodeType("heap_object")
                        .putAttributes("type", heap[1])
                        .putAttributes("function", func.signature);
                if (!heap[2].equals("-1")) {
                    heapNode.putAttributes("line", heap[2]);
                    heapNode.putAttributes("column", heap[3]);
                }
                nodes.add(heapNode.build());
            }
        }

        nextGlobalId = 1000000;

        for (CfgDataStructures.FunctionCfgInfo func : functions) {
            long cfgEntryId = nextGlobalId++;

            edges.add(Edge.newBuilder()
                    .setFrom(func.signature).setTo(String.valueOf(cfgEntryId))
                    .setRelation("contains").setConfidence("accurate")
                    .build());

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                edges.add(Edge.newBuilder()
                        .setFrom(func.signature)
                        .setTo(String.valueOf(paramId))
                        .setRelation("parameter_to").setConfidence("accurate")
                        .build());
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                if (var.definingInstrId != 0) {
                    edges.add(Edge.newBuilder()
                            .setFrom(String.valueOf(varId)).setTo(String.valueOf(var.definingInstrId))
                            .setRelation("defined_at").setConfidence("accurate")
                            .build());
                }
            }

            java.util.Set<String> knownVars = new java.util.HashSet<>();
            for (CfgDataStructures.VarInfo var : func.localVars) knownVars.add(var.name);
            for (String[] param : func.parameters) knownVars.add(param[0]);

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                edges.add(Edge.newBuilder()
                        .setFrom(String.valueOf(cfgEntryId)).setTo(String.valueOf(bb.id))
                        .setRelation("contains").setConfidence("accurate")
                        .build());

                for (int idx = 0; idx < bb.instructions.size(); idx++) {
                    CfgDataStructures.InstructionInfo instr = bb.instructions.get(idx);
                    edges.add(Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(instr.id))
                            .setRelation("contains").setConfidence("accurate")
                            .build());

                    if ("call".equals(instr.kind) && !instr.callTarget.isEmpty()) {
                        edges.add(Edge.newBuilder()
                                .setFrom(String.valueOf(instr.id)).setTo(instr.callTarget)
                                .setRelation("calls").setConfidence("may")
                                .build());

                        for (int ai = 0; ai < instr.callArgs.size(); ai++) {
                            String argText = instr.callArgs.get(ai).trim();
                            if (CfgUtils.isSimpleIdentifier(argText)) {
                                edges.add(Edge.newBuilder()
                                        .setFrom(String.valueOf(instr.id)).setTo(instr.callTarget)
                                        .setRelation("argument_to").setConfidence("may")
                                        .putAttributes("arg_index", String.valueOf(ai))
                                        .putAttributes("arg_name", argText)
                                        .build());
                            }
                        }
                    }

                    if ("new".equals(instr.kind) && !instr.newType.isEmpty()) {
                        edges.add(Edge.newBuilder()
                                .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(instr.id))
                                .setRelation("points_to").setConfidence("accurate")
                                .build());
                    }

                    if ("assign".equals(instr.kind) && !instr.assignedVar.isEmpty()) {
                        edges.add(Edge.newBuilder()
                                .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(instr.id))
                                .setRelation("assigns").setConfidence("accurate")
                                .build());

                        if (instr.text != null && instr.text.contains("(") && instr.text.contains(")")) {
                            for (int pi = idx - 1; pi >= 0; pi--) {
                                CfgDataStructures.InstructionInfo prev = bb.instructions.get(pi);
                                if ("call".equals(prev.kind) && !prev.callTarget.isEmpty()) {
                                    edges.add(Edge.newBuilder()
                                            .setFrom(prev.callTarget).setTo(String.valueOf(instr.id))
                                            .setRelation("returns_to").setConfidence("may")
                                            .build());
                                    break;
                                }
                            }
                        }

                        Long assocNewId = CfgDataStructures.newInstrForAssign.get(instr.id);
                        if (assocNewId != null) {
                            edges.add(Edge.newBuilder()
                                    .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(assocNewId))
                                    .setRelation("bridge").setConfidence("accurate")
                                    .build());
                        }
                    }

                    java.util.Set<String> seen = new java.util.LinkedHashSet<>();
                    for (String usedName : instr.usedVars) {
                        if (knownVars.contains(usedName) && seen.add(usedName)) {
                            edges.add(Edge.newBuilder()
                                    .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(instr.id))
                                    .setRelation("use").setConfidence("accurate")
                                    .putAttributes("var_name", usedName)
                                    .build());
                        }
                    }
                }

                if ("jump".equals(bb.terminatorType)) {
                    edges.add(Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(bb.terminatorJumpTarget))
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "unconditional")
                            .build());
                } else if ("branch".equals(bb.terminatorType)) {
                    edges.add(Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(bb.terminatorTrueBB))
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "true")
                            .putAttributes("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "")
                            .build());
                    edges.add(Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(bb.terminatorFalseBB))
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "false")
                            .putAttributes("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "")
                            .build());
                }
            }

            for (String call : func.calls) {
                edges.add(Edge.newBuilder()
                        .setFrom(func.signature).setTo(call)
                        .setRelation("calls").setConfidence("may")
                        .build());
            }
        }

        WorkerMessage fragmentMsg = WorkerMessage.newBuilder()
                .setWorkerId("java-cfg-worker")
                .setFragment(GraphFragment.newBuilder()
                        .setTraceId(traceId)
                        .addAllNodes(nodes)
                        .addAllEdges(edges)
                        .build())
                .build();
        requestObserver.onNext(fragmentMsg);

        WorkerMessage completedMsg = WorkerMessage.newBuilder()
                .setWorkerId("java-cfg-worker")
                .setCompleted(TaskCompleted.newBuilder()
                        .setTraceId(traceId)
                        .setSuccess(true)
                        .setSimpleText("parsed " + sourceFile)
                        .build())
                .build();
        requestObserver.onNext(completedMsg);

        requestObserver.onCompleted();

        finishLatch.await(5, java.util.concurrent.TimeUnit.SECONDS);
        channel.shutdown();
    }

    private static String escapeJson(String s) {
        if (s == null) return "";
        StringBuilder r = new StringBuilder();
        for (char c : s.toCharArray()) {
            switch (c) {
                case '"': r.append("\\\""); break;
                case '\\': r.append("\\\\"); break;
                case '\n': r.append("\\n"); break;
                case '\r': r.append("\\r"); break;
                case '\t': r.append("\\t"); break;
                default: r.append(c);
            }
        }
        return r.toString();
    }

    private static String outputJson(List<CfgDataStructures.FunctionCfgInfo> functions) {
        StringBuilder ss = new StringBuilder();
        ss.append("{\"nodes\":[");

        boolean firstNode = true;
        // TODO: nextGlobalId - 当前使用硬编码大数值避免ID冲突，长期方案应改为：
        // 1. 外部工具不直接分配数字ID，而是发送字符串名称（函数签名等）
        // 2. 由 orchestrator 的 node_name_to_id map 统一处理ID分配
        // 3. CFG内部节点（BB、instruction）使用工具前缀命名空间或由orchestrator分配
        long nextGlobalId = 1000000;

        for (CfgDataStructures.FunctionCfgInfo func : functions) {
            if (!firstNode) ss.append(",");
            firstNode = false;
            ss.append("{\"id\":\"").append(escapeJson(func.signature)).append("\"");
            ss.append(",\"type\":\"method\"");
            ss.append(",\"name\":\"").append(escapeJson(func.name)).append("\"");
            ss.append(",\"return_type\":\"").append(escapeJson(func.returnType)).append("\"");
            if (func.className != null && !func.className.isEmpty()) {
                ss.append(",\"class\":\"").append(escapeJson(func.className)).append("\"");
            }
            ss.append(",\"source_file\":\"").append(escapeJson(func.sourceFile)).append("\"");
            if (func.startLine >= 0) {
                ss.append(",\"start_line\":").append(func.startLine);
                ss.append(",\"start_column\":").append(func.startColumn);
                ss.append(",\"end_line\":").append(func.endLine);
                ss.append(",\"end_column\":").append(func.endColumn);
            }
            if (func.nameStartLine >= 0) {
                ss.append(",\"name_start_line\":").append(func.nameStartLine);
                ss.append(",\"name_start_column\":").append(func.nameStartColumn);
                ss.append(",\"name_end_line\":").append(func.nameEndLine);
                ss.append(",\"name_end_column\":").append(func.nameEndColumn);
            }
            if (func.isNative) {
                ss.append(",\"is_native\":true");
            }

            if (!func.annotations.isEmpty()) {
                ss.append(",\"annotations\":[");
                boolean firstAnn = true;
                for (CfgDataStructures.AnnotationInfo ann : func.annotations) {
                    if (!firstAnn) ss.append(",");
                    firstAnn = false;
                    ss.append("{\"name\":\"").append(escapeJson(ann.name)).append("\"");
                    if (!ann.attributes.isEmpty()) {
                        ss.append(",\"attributes\":{");
                        boolean firstAttr = true;
                        for (Map.Entry<String, String> entry : ann.attributes.entrySet()) {
                            if (!firstAttr) ss.append(",");
                            firstAttr = false;
                            ss.append("\"").append(escapeJson(entry.getKey())).append("\":\"").append(escapeJson(entry.getValue())).append("\"");
                        }
                        ss.append("}");
                    }
                    ss.append("}");
                }
                ss.append("]");
            }

            ss.append("}");

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                ss.append(",{\"id\":\"").append(paramId).append("\"");
                ss.append(",\"type\":\"parameter\"");
                ss.append(",\"name\":\"").append(escapeJson(func.parameters.get(pi)[0])).append("\"");
                ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
                ss.append("}");
            }

            long cfgEntryId = nextGlobalId++;
            ss.append(",{\"id\":\"").append(cfgEntryId).append("\"");
            ss.append(",\"type\":\"cfg_entry\"");
            ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
            ss.append(",\"entry_bb\":\"").append(func.entryBB).append("\"");
            ss.append("}");

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                ss.append(",{\"id\":\"").append(bb.id).append("\"");
                ss.append(",\"type\":\"basic_block\"");
                ss.append(",\"label\":\"").append(escapeJson(bb.label)).append("\"");
                ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
                ss.append("}");

                for (CfgDataStructures.InstructionInfo instr : bb.instructions) {
                    ss.append(",{\"id\":\"").append(instr.id).append("\"");
                    ss.append(",\"type\":\"instruction\"");
                    ss.append(",\"kind\":\"").append(escapeJson(instr.kind)).append("\"");
                    ss.append(",\"text\":\"").append(escapeJson(instr.text)).append("\"");
                    ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
                    if (instr.hasLocation) {
                        ss.append(",\"start_line\":").append(instr.start.line);
                        ss.append(",\"start_column\":").append(instr.start.column);
                        ss.append(",\"end_line\":").append(instr.end.line);
                        ss.append(",\"end_column\":").append(instr.end.column);
                    }
                    if (!instr.callTarget.isEmpty()) {
                        ss.append(",\"call_target\":\"").append(escapeJson(instr.callTarget)).append("\"");
                    }
                    if (!instr.newType.isEmpty()) {
                        ss.append(",\"new_type\":\"").append(escapeJson(instr.newType)).append("\"");
                    }
                    if (!instr.assignedVar.isEmpty()) {
                        ss.append(",\"assigned_var\":\"").append(escapeJson(instr.assignedVar)).append("\"");
                    }
                    ss.append("}");
                }
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                ss.append(",{\"id\":\"").append(varId).append("\"");
                ss.append(",\"type\":\"variable\"");
                ss.append(",\"name\":\"").append(escapeJson(var.name)).append("\"");
                ss.append(",\"var_type\":\"").append(escapeJson(var.type)).append("\"");
                ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
                if (var.startLine >= 0) {
                    ss.append(",\"start_line\":").append(var.startLine);
                    ss.append(",\"start_column\":").append(var.startColumn);
                    ss.append(",\"end_line\":").append(var.endLine);
                    ss.append(",\"end_column\":").append(var.endColumn);
                }
                ss.append("}");
            }

            for (String[] heap : func.heapObjects) {
                ss.append(",{\"id\":\"").append(escapeJson(heap[0])).append("\"");
                ss.append(",\"type\":\"heap_object\"");
                ss.append(",\"heap_type\":\"").append(escapeJson(heap[1])).append("\"");
                ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
                if (!heap[2].equals("-1")) {
                    ss.append(",\"line\":").append(heap[2]);
                    ss.append(",\"column\":").append(heap[3]);
                }
                ss.append("}");
            }
        }

        ss.append("],\"edges\":[");

        boolean[] firstEdge = {true};
        java.util.function.BiConsumer<String, String> edgeStart = (from, to) -> {
            if (!firstEdge[0]) ss.append(",");
            firstEdge[0] = false;
            ss.append("{\"from\":\"").append(escapeJson(from)).append("\"");
            ss.append(",\"to\":\"").append(escapeJson(to)).append("\"");
        };

        nextGlobalId = 1000000;

        for (CfgDataStructures.FunctionCfgInfo func : functions) {
            long cfgEntryId = nextGlobalId++;

            edgeStart.accept(func.signature, String.valueOf(cfgEntryId));
            ss.append(",\"relation\":\"contains\",\"confidence\":\"accurate\"}");

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                edgeStart.accept(func.signature, String.valueOf(paramId));
                ss.append(",\"relation\":\"parameter_to\",\"confidence\":\"accurate\"}");
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                if (var.definingInstrId != 0) {
                    edgeStart.accept(String.valueOf(varId), String.valueOf(var.definingInstrId));
                    ss.append(",\"relation\":\"defined_at\",\"confidence\":\"accurate\"}");
                }
            }

            java.util.Set<String> knownVars = new java.util.HashSet<>();
            for (CfgDataStructures.VarInfo var : func.localVars) knownVars.add(var.name);
            for (String[] param : func.parameters) knownVars.add(param[0]);

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                edgeStart.accept(String.valueOf(cfgEntryId), String.valueOf(bb.id));
                ss.append(",\"relation\":\"contains\",\"confidence\":\"accurate\"}");

                for (int idx = 0; idx < bb.instructions.size(); idx++) {
                    CfgDataStructures.InstructionInfo instr = bb.instructions.get(idx);

                    edgeStart.accept(String.valueOf(bb.id), String.valueOf(instr.id));
                    ss.append(",\"relation\":\"contains\",\"confidence\":\"accurate\"}");

                    if ("call".equals(instr.kind) && !instr.callTarget.isEmpty()) {
                        edgeStart.accept(String.valueOf(instr.id), instr.callTarget);
                        ss.append(",\"relation\":\"calls\",\"confidence\":\"may\"}");

                        for (int ai = 0; ai < instr.callArgs.size(); ai++) {
                            String argText = instr.callArgs.get(ai).trim();
                            if (CfgUtils.isSimpleIdentifier(argText)) {
                                edgeStart.accept(String.valueOf(instr.id), instr.callTarget);
                                ss.append(",\"relation\":\"argument_to\",\"confidence\":\"may\"");
                                ss.append(",\"arg_index\":").append(ai);
                                ss.append(",\"arg_name\":\"").append(escapeJson(argText)).append("\"}");
                            }
                        }
                    }

                    if ("new".equals(instr.kind) && !instr.newType.isEmpty()) {
                        edgeStart.accept(String.valueOf(instr.id), String.valueOf(instr.id));
                        ss.append(",\"relation\":\"points_to\",\"confidence\":\"accurate\"}");
                    }

                    if ("assign".equals(instr.kind) && !instr.assignedVar.isEmpty()) {
                        edgeStart.accept(String.valueOf(instr.id), String.valueOf(instr.id));
                        ss.append(",\"relation\":\"assigns\",\"confidence\":\"accurate\"}");

                        if (instr.text != null && instr.text.contains("(") && instr.text.contains(")")) {
                            for (int pi = idx - 1; pi >= 0; pi--) {
                                CfgDataStructures.InstructionInfo prev = bb.instructions.get(pi);
                                if ("call".equals(prev.kind) && !prev.callTarget.isEmpty()) {
                                    edgeStart.accept(prev.callTarget, String.valueOf(instr.id));
                                    ss.append(",\"relation\":\"returns_to\",\"confidence\":\"may\"}");
                                    break;
                                }
                            }
                        }

                        Long assocNewId = CfgDataStructures.newInstrForAssign.get(instr.id);
                        if (assocNewId != null) {
                            edgeStart.accept(String.valueOf(instr.id), String.valueOf(assocNewId));
                            ss.append(",\"relation\":\"bridge\",\"confidence\":\"accurate\"}");
                        }
                    }

                    java.util.Set<String> seen = new java.util.LinkedHashSet<>();
                    for (String usedName : instr.usedVars) {
                        if (knownVars.contains(usedName) && seen.add(usedName)) {
                            edgeStart.accept(String.valueOf(instr.id), String.valueOf(instr.id));
                            ss.append(",\"relation\":\"use\",\"confidence\":\"accurate\"");
                            ss.append(",\"var_name\":\"").append(escapeJson(usedName)).append("\"}");
                        }
                    }
                }

                if ("jump".equals(bb.terminatorType)) {
                    edgeStart.accept(String.valueOf(bb.id), String.valueOf(bb.terminatorJumpTarget));
                    ss.append(",\"relation\":\"control_flow\",\"confidence\":\"accurate\"");
                    ss.append(",\"branch\":\"unconditional\"}");
                } else if ("branch".equals(bb.terminatorType)) {
                    edgeStart.accept(String.valueOf(bb.id), String.valueOf(bb.terminatorTrueBB));
                    ss.append(",\"relation\":\"control_flow\",\"confidence\":\"accurate\"");
                    ss.append(",\"branch\":\"true\",\"condition\":\"").append(escapeJson(bb.terminatorCondition)).append("\"}");

                    edgeStart.accept(String.valueOf(bb.id), String.valueOf(bb.terminatorFalseBB));
                    ss.append(",\"relation\":\"control_flow\",\"confidence\":\"accurate\"");
                    ss.append(",\"branch\":\"false\",\"condition\":\"").append(escapeJson(bb.terminatorCondition)).append("\"}");
                }
            }

            for (String call : func.calls) {
                edgeStart.accept(func.signature, call);
                ss.append(",\"relation\":\"calls\",\"confidence\":\"may\"}");
            }
        }

        ss.append("]}");
        return ss.toString();
    }
}
