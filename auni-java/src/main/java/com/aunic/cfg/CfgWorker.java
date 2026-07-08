package com.aunic.cfg;

import com.github.javaparser.JavaParser;
import com.github.javaparser.ast.CompilationUnit;

import io.grpc.ManagedChannel;
import io.grpc.ManagedChannelBuilder;
import io.grpc.stub.StreamObserver;

import com.aunic.WorkerMessage;
import com.aunic.OrchestrationMessage;
import com.aunic.WorkerReady;
import com.aunic.TaskCompleted;
import com.aunic.GraphFragment;
import com.aunic.AnalysisOrchestratorGrpc;
import com.aunic.worker.AunicWorker;
import com.aunic.worker.TaskContext;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonObject;
import com.google.gson.JsonArray;

import java.io.FileWriter;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.*;
import java.util.concurrent.CountDownLatch;

public class CfgWorker extends AunicWorker {

    private static final String VERSION = "0.2.0";
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

    public CfgWorker(String workerId, int port, String logDir) {
        super(workerId, port, logDir);
    }

    @Override
    protected String getEngineVersion() {
        return "javaparser-" + VERSION;
    }

    @Override
    protected TaskCompleted.Builder handleTask(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
        if ("parse_java".equals(interactionType)) {
            return handleParseJava(traceId, parameters, context);
        }
        return super.handleTask(traceId, interactionType, parameters, context);
    }

    public void processAndSend(String sourceFile) {
        logger.info("processAndSend: " + sourceFile);
        
        try {
            String sourceContent = new String(Files.readAllBytes(Paths.get(sourceFile)));
            JavaParser parser = new JavaParser();
            CompilationUnit cu = parser.parse(sourceContent).getResult()
                    .orElseThrow(() -> new RuntimeException("Failed to parse " + sourceFile));

            List<CfgDataStructures.FunctionCfgInfo> functions = JavaCfgWorker.parseCompilationUnit(cu, sourceFile);

            List<com.aunic.Node> nodes = new ArrayList<>();
            List<com.aunic.Edge> edges = new ArrayList<>();

            buildGraph(functions, nodes, edges);

            logger.info("Parsed " + sourceFile + ": " + nodes.size() + " nodes, " + edges.size() + " edges");

            ManagedChannel ch = ManagedChannelBuilder.forAddress(host, port)
                    .usePlaintext()
                    .build();
            AnalysisOrchestratorGrpc.AnalysisOrchestratorStub st = AnalysisOrchestratorGrpc.newStub(ch);

            CountDownLatch finishLatch = new CountDownLatch(1);

            StreamObserver<com.aunic.OrchestrationMessage> responseObserver = new StreamObserver<com.aunic.OrchestrationMessage>() {
                public void onNext(com.aunic.OrchestrationMessage message) {
                    logger.info("Received unexpected message: " + message);
                }

                public void onError(Throwable t) {
                    logger.error("gRPC error", t);
                    finishLatch.countDown();
                }

                public void onCompleted() {
                    logger.info("Server completed");
                    finishLatch.countDown();
                }
            };

            StreamObserver<WorkerMessage> reqObserver = st.connectWorker(responseObserver);

            WorkerMessage readyMsg = WorkerMessage.newBuilder()
                    .setWorkerId(workerId)
                    .setReady(WorkerReady.newBuilder()
                            .setEngineVersion(getEngineVersion())
                            .setMaxConcurrrentTasks(getMaxConcurrentTasks())
                            .build())
                    .build();
            reqObserver.onNext(readyMsg);
            logger.info("Sent ready message");

            String traceId = "java-" + sourceFile;

            WorkerMessage fragmentMsg = WorkerMessage.newBuilder()
                    .setWorkerId(workerId)
                    .setFragment(GraphFragment.newBuilder()
                            .setTraceId(traceId)
                            .addAllNodes(nodes)
                            .addAllEdges(edges)
                            .build())
                    .build();
            reqObserver.onNext(fragmentMsg);
            logger.info("Sent fragment message");

            WorkerMessage completedMsg = WorkerMessage.newBuilder()
                    .setWorkerId(workerId)
                    .setCompleted(TaskCompleted.newBuilder()
                            .setTraceId(traceId)
                            .setSuccess(true)
                            .setSimpleText("parsed " + sourceFile)
                            .build())
                    .build();
            reqObserver.onNext(completedMsg);
            logger.info("Sent completed message");

            reqObserver.onCompleted();

            finishLatch.await(5, java.util.concurrent.TimeUnit.SECONDS);
            ch.shutdown();
            logger.info("processAndSend completed");

        } catch (Exception e) {
            logger.error("processAndSend failed", e);
            throw new RuntimeException(e);
        }
    }

    private TaskCompleted.Builder handleParseJava(String traceId, Map<String, String> parameters, TaskContext context) {
        String sourceFile = parameters.get("file");
        if (sourceFile == null || sourceFile.isEmpty()) {
            return TaskCompleted.newBuilder()
                    .setSuccess(false)
                    .setErrorMessage("Missing parameter: file");
        }

        try {
            context.logInfo("Parsing Java file: " + sourceFile);
            String sourceContent = new String(Files.readAllBytes(Paths.get(sourceFile)));
            JavaParser parser = new JavaParser();
            CompilationUnit cu = parser.parse(sourceContent).getResult()
                    .orElseThrow(() -> new RuntimeException("Failed to parse " + sourceFile));

            List<CfgDataStructures.FunctionCfgInfo> functions = JavaCfgWorker.parseCompilationUnit(cu, sourceFile);

            List<com.aunic.Node> nodes = new ArrayList<>();
            List<com.aunic.Edge> edges = new ArrayList<>();

            buildGraph(functions, nodes, edges);

            sendGraphFragment(traceId, nodes, edges);

            return TaskCompleted.newBuilder()
                    .setSuccess(true)
                    .setSimpleText("parsed " + sourceFile + ", " + nodes.size() + " nodes, " + edges.size() + " edges");

        } catch (Exception e) {
            context.logError("Failed to parse Java file: " + e.getMessage());
            return TaskCompleted.newBuilder()
                    .setSuccess(false)
                    .setErrorMessage("Parse error: " + e.getMessage());
        }
    }

    private void buildGraph(List<CfgDataStructures.FunctionCfgInfo> functions, List<com.aunic.Node> nodes, List<com.aunic.Edge> edges) {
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
                    .putAttributes("source", func.sourceFile)
                    .putAttributes("accuracy", "accurate");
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
                        .putAttributes("index", String.valueOf(pi))
                        .putAttributes("accuracy", "accurate");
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
                    .putAttributes("accuracy", "accurate")
                    .build());

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                com.aunic.Node.Builder bbNode = com.aunic.Node.newBuilder()
                        .setId(String.valueOf(bb.id))
                        .setNodeType("basic_block")
                        .putAttributes("label", bb.label != null ? bb.label : "")
                        .putAttributes("function", func.signature)
                        .putAttributes("accuracy", "accurate");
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
                            .putAttributes("function", func.signature)
                            .putAttributes("accuracy", "accurate");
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
                        .putAttributes("function", func.signature)
                        .putAttributes("accuracy", "accurate");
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
                        .putAttributes("function", func.signature)
                        .putAttributes("accuracy", "accurate");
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

            edges.add(com.aunic.Edge.newBuilder()
                    .setFrom(func.signature).setTo(String.valueOf(cfgEntryId))
                    .setRelation("contains").setConfidence("accurate")
                    .build());

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                edges.add(com.aunic.Edge.newBuilder()
                        .setFrom(func.signature)
                        .setTo(String.valueOf(paramId))
                        .setRelation("parameter_to").setConfidence("accurate")
                        .build());
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                if (var.definingInstrId != 0) {
                    edges.add(com.aunic.Edge.newBuilder()
                            .setFrom(String.valueOf(varId)).setTo(String.valueOf(var.definingInstrId))
                            .setRelation("defined_at").setConfidence("accurate")
                            .build());
                }
            }

            java.util.Set<String> knownVars = new java.util.HashSet<>();
            for (CfgDataStructures.VarInfo var : func.localVars) knownVars.add(var.name);
            for (String[] param : func.parameters) knownVars.add(param[0]);

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                edges.add(com.aunic.Edge.newBuilder()
                        .setFrom(String.valueOf(cfgEntryId)).setTo(String.valueOf(bb.id))
                        .setRelation("contains").setConfidence("accurate")
                        .build());

                for (int idx = 0; idx < bb.instructions.size(); idx++) {
                    CfgDataStructures.InstructionInfo instr = bb.instructions.get(idx);
                    edges.add(com.aunic.Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(instr.id))
                            .setRelation("contains").setConfidence("accurate")
                            .build());

                    if ("call".equals(instr.kind) && !instr.callTarget.isEmpty()) {
                        edges.add(com.aunic.Edge.newBuilder()
                                .setFrom(String.valueOf(instr.id)).setTo(instr.callTarget)
                                .setRelation("calls").setConfidence("may")
                                .build());

                        for (int ai = 0; ai < instr.callArgs.size(); ai++) {
                            String argText = instr.callArgs.get(ai).trim();
                            if (CfgUtils.isSimpleIdentifier(argText)) {
                                edges.add(com.aunic.Edge.newBuilder()
                                        .setFrom(String.valueOf(instr.id)).setTo(instr.callTarget)
                                        .setRelation("argument_to").setConfidence("may")
                                        .putAttributes("arg_index", String.valueOf(ai))
                                        .putAttributes("arg_name", argText)
                                        .build());
                            }
                        }
                    }

                    if ("new".equals(instr.kind) && !instr.newType.isEmpty()) {
                        edges.add(com.aunic.Edge.newBuilder()
                                .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(instr.id))
                                .setRelation("points_to").setConfidence("accurate")
                                .build());
                    }

                    if ("assign".equals(instr.kind) && !instr.assignedVar.isEmpty()) {
                        edges.add(com.aunic.Edge.newBuilder()
                                .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(instr.id))
                                .setRelation("assigns").setConfidence("accurate")
                                .build());

                        if (instr.text != null && instr.text.contains("(") && instr.text.contains(")")) {
                            for (int pi = idx - 1; pi >= 0; pi--) {
                                CfgDataStructures.InstructionInfo prev = bb.instructions.get(pi);
                                if ("call".equals(prev.kind) && !prev.callTarget.isEmpty()) {
                                    edges.add(com.aunic.Edge.newBuilder()
                                            .setFrom(prev.callTarget).setTo(String.valueOf(instr.id))
                                            .setRelation("returns_to").setConfidence("may")
                                            .build());
                                    break;
                                }
                            }
                        }

                        Long assocNewId = CfgDataStructures.newInstrForAssign.get(instr.id);
                        if (assocNewId != null) {
                            edges.add(com.aunic.Edge.newBuilder()
                                    .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(assocNewId))
                                    .setRelation("bridge").setConfidence("accurate")
                                    .build());
                        }
                    }

                    java.util.Set<String> seen = new java.util.LinkedHashSet<>();
                    for (String usedName : instr.usedVars) {
                        if (knownVars.contains(usedName) && seen.add(usedName)) {
                            edges.add(com.aunic.Edge.newBuilder()
                                    .setFrom(String.valueOf(instr.id)).setTo(String.valueOf(instr.id))
                                    .setRelation("use").setConfidence("accurate")
                                    .putAttributes("var_name", usedName)
                                    .build());
                        }
                    }
                }

                if ("jump".equals(bb.terminatorType)) {
                    edges.add(com.aunic.Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(bb.terminatorJumpTarget))
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "unconditional")
                            .build());
                } else if ("branch".equals(bb.terminatorType)) {
                    edges.add(com.aunic.Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(bb.terminatorTrueBB))
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "true")
                            .putAttributes("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "")
                            .build());
                    edges.add(com.aunic.Edge.newBuilder()
                            .setFrom(String.valueOf(bb.id)).setTo(String.valueOf(bb.terminatorFalseBB))
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "false")
                            .putAttributes("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "")
                            .build());
                }
            }

            for (String call : func.calls) {
                edges.add(com.aunic.Edge.newBuilder()
                        .setFrom(func.signature).setTo(call)
                        .setRelation("calls").setConfidence("may")
                        .build());
            }
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 1) {
            printUsage();
            return;
        }

        if ("--version".equals(args[0])) {
            JsonObject versionInfo = new JsonObject();
            versionInfo.addProperty("worker_version", VERSION);
            versionInfo.addProperty("engine", "javaparser");
            System.out.println(GSON.toJson(versionInfo));
            return;
        }

        String outputFile = "";
        String sourceFile = "";
        int grpcPort = 0;
        String workerId = "java-cfg-worker";
        String logDir = "./logs";

        for (int i = 0; i < args.length; i++) {
            if ("-o".equals(args[i]) && i + 1 < args.length) {
                outputFile = args[++i];
            } else if (args[i].startsWith("--grpc-port=")) {
                grpcPort = Integer.parseInt(args[i].substring("--grpc-port=".length()));
            } else if (args[i].startsWith("--port=")) {
                grpcPort = Integer.parseInt(args[i].substring("--port=".length()));
            } else if (args[i].startsWith("--worker-id=")) {
                workerId = args[i].substring("--worker-id=".length());
            } else if (args[i].startsWith("--log-dir=")) {
                logDir = args[i].substring("--log-dir=".length());
            } else if (!args[i].startsWith("-")) {
                sourceFile = args[i];
            }
        }

        if (sourceFile.isEmpty() && grpcPort == 0) {
            System.err.println("ERROR: No source file specified and no gRPC port provided");
            printUsage();
            System.exit(1);
        }

        if (grpcPort > 0) {
            CfgWorker worker = new CfgWorker(workerId, grpcPort, logDir);

            Runtime.getRuntime().addShutdownHook(new Thread(() -> {
                worker.shutdown();
            }));

            if (!sourceFile.isEmpty()) {
                worker.processAndSend(sourceFile);
            } else {
                worker.start();
            }
        } else {
            final String finalSourceFile = sourceFile;
            String sourceContent = new String(Files.readAllBytes(Paths.get(finalSourceFile)));
            JavaParser parser = new JavaParser();
            CompilationUnit cu = parser.parse(sourceContent).getResult()
                    .orElseThrow(() -> new RuntimeException("Failed to parse " + finalSourceFile));

            List<CfgDataStructures.FunctionCfgInfo> functions = JavaCfgWorker.parseCompilationUnit(cu, sourceFile);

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

    private static void printUsage() {
        System.err.println("Usage: cfg-worker [options] [source_file]");
        System.err.println("Options:");
        System.err.println("  --version              Print version info as JSON and exit");
        System.err.println("  -o <file>              Output JSON file (default: stdout)");
        System.err.println("  --grpc-port=<port>     Send results via gRPC");
        System.err.println("  --port=<port>          Same as --grpc-port");
        System.err.println("  --worker-id=<id>       Worker ID for gRPC mode");
        System.err.println("  --log-dir=<dir>        Log directory");
    }

    private static String outputJson(List<CfgDataStructures.FunctionCfgInfo> functions) {
        JsonObject result = new JsonObject();
        JsonArray nodesArray = new JsonArray();
        JsonArray edgesArray = new JsonArray();

        long nextGlobalId = 1000000;

        Map<String, Long> nodeIdMap = new LinkedHashMap<>();

        for (CfgDataStructures.FunctionCfgInfo func : functions) {
            JsonObject funcNode = new JsonObject();
            funcNode.addProperty("id", func.signature);
            funcNode.addProperty("type", "method");
            funcNode.addProperty("name", func.name);
            funcNode.addProperty("return_type", func.returnType);
            funcNode.addProperty("source_file", func.sourceFile);
            funcNode.addProperty("accuracy", "accurate");
            if (func.className != null && !func.className.isEmpty()) {
                funcNode.addProperty("class", func.className);
            }
            if (func.startLine >= 0) {
                funcNode.addProperty("start_line", func.startLine);
                funcNode.addProperty("start_column", func.startColumn);
                funcNode.addProperty("end_line", func.endLine);
                funcNode.addProperty("end_column", func.endColumn);
            }
            if (func.nameStartLine >= 0) {
                funcNode.addProperty("name_start_line", func.nameStartLine);
                funcNode.addProperty("name_start_column", func.nameStartColumn);
                funcNode.addProperty("name_end_line", func.nameEndLine);
                funcNode.addProperty("name_end_column", func.nameEndColumn);
            }
            if (func.isNative) {
                funcNode.addProperty("is_native", true);
            }
            nodesArray.add(funcNode);
            nodeIdMap.put("func:" + func.signature, 0L);

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                JsonObject paramNode = new JsonObject();
                paramNode.addProperty("id", String.valueOf(paramId));
                paramNode.addProperty("type", "parameter");
                paramNode.addProperty("name", func.parameters.get(pi)[0]);
                paramNode.addProperty("function", func.signature);
                paramNode.addProperty("index", pi);
                paramNode.addProperty("accuracy", "accurate");
                nodesArray.add(paramNode);
            }

            long cfgEntryId = nextGlobalId++;
            JsonObject cfgEntryNode = new JsonObject();
            cfgEntryNode.addProperty("id", String.valueOf(cfgEntryId));
            cfgEntryNode.addProperty("type", "cfg_entry");
            cfgEntryNode.addProperty("function", func.signature);
            cfgEntryNode.addProperty("entry_bb", String.valueOf(func.entryBB));
            cfgEntryNode.addProperty("accuracy", "accurate");
            nodesArray.add(cfgEntryNode);

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                JsonObject bbNode = new JsonObject();
                bbNode.addProperty("id", String.valueOf(bb.id));
                bbNode.addProperty("type", "basic_block");
                bbNode.addProperty("label", bb.label != null ? bb.label : "");
                bbNode.addProperty("function", func.signature);
                bbNode.addProperty("accuracy", "accurate");
                nodesArray.add(bbNode);

                for (CfgDataStructures.InstructionInfo instr : bb.instructions) {
                    JsonObject instrNode = new JsonObject();
                    instrNode.addProperty("id", String.valueOf(instr.id));
                    instrNode.addProperty("type", "instruction");
                    instrNode.addProperty("kind", instr.kind != null ? instr.kind : "");
                    instrNode.addProperty("text", instr.text != null ? instr.text : "");
                    instrNode.addProperty("function", func.signature);
                    instrNode.addProperty("accuracy", "accurate");
                    if (instr.hasLocation) {
                        instrNode.addProperty("start_line", instr.start.line);
                        instrNode.addProperty("start_column", instr.start.column);
                        instrNode.addProperty("end_line", instr.end.line);
                        instrNode.addProperty("end_column", instr.end.column);
                    }
                    if (!instr.callTarget.isEmpty()) {
                        instrNode.addProperty("call_target", instr.callTarget);
                    }
                    if (!instr.newType.isEmpty()) {
                        instrNode.addProperty("new_type", instr.newType);
                    }
                    if (!instr.assignedVar.isEmpty()) {
                        instrNode.addProperty("assigned_var", instr.assignedVar);
                    }
                    nodesArray.add(instrNode);
                }
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                JsonObject varNode = new JsonObject();
                varNode.addProperty("id", String.valueOf(varId));
                varNode.addProperty("type", "variable");
                varNode.addProperty("name", var.name);
                varNode.addProperty("var_type", var.type);
                varNode.addProperty("function", func.signature);
                varNode.addProperty("accuracy", "accurate");
                if (var.startLine >= 0) {
                    varNode.addProperty("start_line", var.startLine);
                    varNode.addProperty("start_column", var.startColumn);
                    varNode.addProperty("end_line", var.endLine);
                    varNode.addProperty("end_column", var.endColumn);
                }
                nodesArray.add(varNode);
            }

            for (String[] heap : func.heapObjects) {
                JsonObject heapNode = new JsonObject();
                heapNode.addProperty("id", heap[0]);
                heapNode.addProperty("type", "heap_object");
                heapNode.addProperty("heap_type", heap[1]);
                heapNode.addProperty("function", func.signature);
                heapNode.addProperty("accuracy", "accurate");
                if (!heap[2].equals("-1")) {
                    heapNode.addProperty("line", Integer.parseInt(heap[2]));
                    heapNode.addProperty("column", Integer.parseInt(heap[3]));
                }
                nodesArray.add(heapNode);
            }
        }

        nextGlobalId = 1000000;

        for (CfgDataStructures.FunctionCfgInfo func : functions) {
            long cfgEntryId = nextGlobalId++;

            edgesArray.add(createEdge(func.signature, String.valueOf(cfgEntryId), "contains", "accurate"));

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                long paramId = nextGlobalId++;
                edgesArray.add(createEdge(func.signature, String.valueOf(paramId), "parameter_to", "accurate"));
            }

            for (CfgDataStructures.VarInfo var : func.localVars) {
                long varId = nextGlobalId++;
                if (var.definingInstrId != 0) {
                    edgesArray.add(createEdge(String.valueOf(varId), String.valueOf(var.definingInstrId), "defined_at", "accurate"));
                }
            }

            java.util.Set<String> knownVars = new java.util.HashSet<>();
            for (CfgDataStructures.VarInfo var : func.localVars) knownVars.add(var.name);
            for (String[] param : func.parameters) knownVars.add(param[0]);

            for (CfgDataStructures.BasicBlockInfo bb : func.blocks) {
                edgesArray.add(createEdge(String.valueOf(cfgEntryId), String.valueOf(bb.id), "contains", "accurate"));

                for (int idx = 0; idx < bb.instructions.size(); idx++) {
                    CfgDataStructures.InstructionInfo instr = bb.instructions.get(idx);

                    edgesArray.add(createEdge(String.valueOf(bb.id), String.valueOf(instr.id), "contains", "accurate"));

                    if ("call".equals(instr.kind) && !instr.callTarget.isEmpty()) {
                        edgesArray.add(createEdge(String.valueOf(instr.id), instr.callTarget, "calls", "may"));

                        for (int ai = 0; ai < instr.callArgs.size(); ai++) {
                            String argText = instr.callArgs.get(ai).trim();
                            if (CfgUtils.isSimpleIdentifier(argText)) {
                                JsonObject edge = createEdge(String.valueOf(instr.id), instr.callTarget, "argument_to", "may");
                                edge.addProperty("arg_index", ai);
                                edge.addProperty("arg_name", argText);
                                edgesArray.add(edge);
                            }
                        }
                    }

                    if ("new".equals(instr.kind) && !instr.newType.isEmpty()) {
                        edgesArray.add(createEdge(String.valueOf(instr.id), String.valueOf(instr.id), "points_to", "accurate"));
                    }

                    if ("assign".equals(instr.kind) && !instr.assignedVar.isEmpty()) {
                        edgesArray.add(createEdge(String.valueOf(instr.id), String.valueOf(instr.id), "assigns", "accurate"));

                        if (instr.text != null && instr.text.contains("(") && instr.text.contains(")")) {
                            for (int pi = idx - 1; pi >= 0; pi--) {
                                CfgDataStructures.InstructionInfo prev = bb.instructions.get(pi);
                                if ("call".equals(prev.kind) && !prev.callTarget.isEmpty()) {
                                    edgesArray.add(createEdge(prev.callTarget, String.valueOf(instr.id), "returns_to", "may"));
                                    break;
                                }
                            }
                        }

                        Long assocNewId = CfgDataStructures.newInstrForAssign.get(instr.id);
                        if (assocNewId != null) {
                            edgesArray.add(createEdge(String.valueOf(instr.id), String.valueOf(assocNewId), "bridge", "accurate"));
                        }
                    }

                    java.util.Set<String> seen = new java.util.LinkedHashSet<>();
                    for (String usedName : instr.usedVars) {
                        if (knownVars.contains(usedName) && seen.add(usedName)) {
                            JsonObject edge = createEdge(String.valueOf(instr.id), String.valueOf(instr.id), "use", "accurate");
                            edge.addProperty("var_name", usedName);
                            edgesArray.add(edge);
                        }
                    }
                }

                if ("jump".equals(bb.terminatorType)) {
                    JsonObject edge = createEdge(String.valueOf(bb.id), String.valueOf(bb.terminatorJumpTarget), "control_flow", "accurate");
                    edge.addProperty("branch", "unconditional");
                    edgesArray.add(edge);
                } else if ("branch".equals(bb.terminatorType)) {
                    JsonObject edgeTrue = createEdge(String.valueOf(bb.id), String.valueOf(bb.terminatorTrueBB), "control_flow", "accurate");
                    edgeTrue.addProperty("branch", "true");
                    edgeTrue.addProperty("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "");
                    edgesArray.add(edgeTrue);

                    JsonObject edgeFalse = createEdge(String.valueOf(bb.id), String.valueOf(bb.terminatorFalseBB), "control_flow", "accurate");
                    edgeFalse.addProperty("branch", "false");
                    edgeFalse.addProperty("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "");
                    edgesArray.add(edgeFalse);
                }
            }

            for (String call : func.calls) {
                edgesArray.add(createEdge(func.signature, call, "calls", "may"));
            }
        }

        result.add("nodes", nodesArray);
        result.add("edges", edgesArray);

        return GSON.toJson(result);
    }

    private static JsonObject createEdge(String from, String to, String relation, String confidence) {
        JsonObject edge = new JsonObject();
        edge.addProperty("from", from);
        edge.addProperty("to", to);
        edge.addProperty("relation", relation);
        edge.addProperty("confidence", confidence);
        return edge;
    }
}