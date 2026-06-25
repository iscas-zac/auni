package com.aunic.cfg;

import com.github.javaparser.JavaParser;
import com.github.javaparser.ast.CompilationUnit;
import com.github.javaparser.ast.body.MethodDeclaration;
import com.github.javaparser.ast.body.ClassOrInterfaceDeclaration;
import com.github.javaparser.ast.stmt.*;
import com.github.javaparser.ast.expr.*;
import com.github.javaparser.ast.body.AnnotationDeclaration;
import com.github.javaparser.ast.body.AnnotationMemberDeclaration;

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

import java.io.File;
import java.io.FileInputStream;
import java.io.FileWriter;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.*;
import java.util.concurrent.CountDownLatch;
import java.util.stream.Collectors;

public class JavaCfgWorker {

    private static final String VERSION = "0.1.0";

    static class Location {
        int line;
        int column;
        int offset;

        Location(int line, int column, int offset) {
            this.line = line;
            this.column = column;
            this.offset = offset;
        }
    }

    static class InstructionInfo {
        String id;
        String kind;
        String text;
        Location start;
        Location end;
        boolean hasLocation;
    }

    static class BasicBlockInfo {
        String id;
        String label;
        List<InstructionInfo> instructions = new ArrayList<>();
        String terminatorType = "";
        String terminatorCondition = "";
        String terminatorTrueBB = "";
        String terminatorFalseBB = "";
        String terminatorJumpTarget = "";
    }

    static class FunctionCfgInfo {
        String name;
        String signature;
        String returnType;
        List<String[]> parameters = new ArrayList<>();
        List<String> calls = new ArrayList<>();
        String sourceFile;
        boolean isMethod;
        String className;
        String entryBB;
        int startLine = -1;
        boolean isNative = false;
        List<BasicBlockInfo> blocks = new ArrayList<>();
        List<AnnotationInfo> annotations = new ArrayList<>();
        java.util.Map<String, String> localMethodSigs = new java.util.LinkedHashMap<>();
    }

    static class AnnotationInfo {
        String name;
        Map<String, String> attributes = new LinkedHashMap<>();

        AnnotationInfo(String name) {
            this.name = name;
        }
    }

    static class CfgBuilder {
        private final String funcSig;
        private int bbCounter = 0;
        private int instrCounter = 0;
        private BasicBlockInfo currentBB = null;
        private boolean hasCurrentBB = false;
        private final List<BasicBlockInfo> finishedBlocks = new ArrayList<>();

        CfgBuilder(String funcSig) {
            this.funcSig = funcSig;
        }

        String nextBBId(String hint) {
            return funcSig + "__BB" + (bbCounter++) + "_" + hint;
        }

        String nextInstrId(String kind) {
            return funcSig + "__i" + (instrCounter++) + "_" + kind;
        }

        BasicBlockInfo currentBB() {
            return currentBB;
        }

        void startBB(String hint) {
            if (hasCurrentBB && !currentBB.instructions.isEmpty()) {
                if (currentBB.terminatorType.isEmpty()) {
                    currentBB.terminatorType = "jump";
                    currentBB.terminatorJumpTarget = "";
                }
                finishedBlocks.add(currentBB);
            }
            currentBB = new BasicBlockInfo();
            currentBB.id = nextBBId(hint);
            currentBB.label = hint;
            hasCurrentBB = true;
        }

        void setTerminatorJump(String target) {
            currentBB.terminatorType = "jump";
            currentBB.terminatorJumpTarget = target;
        }

        void setTerminatorBranch(String condition, String trueBB, String falseBB) {
            currentBB.terminatorType = "branch";
            currentBB.terminatorCondition = condition;
            currentBB.terminatorTrueBB = trueBB;
            currentBB.terminatorFalseBB = falseBB;
        }

        void setTerminatorReturn() {
            currentBB.terminatorType = "return";
        }

        void setTerminatorUnreachable() {
            currentBB.terminatorType = "unreachable";
        }

        void addInstruction(String kind, String text, com.github.javaparser.ast.Node node) {
            InstructionInfo instr = new InstructionInfo();
            instr.id = nextInstrId(kind);
            instr.kind = kind;
            instr.text = text;

            if (node.getRange().isPresent() && node.getTokenRange().isPresent()) {
                var range = node.getRange().get();
                instr.start = new Location(range.begin.line - 1, range.begin.column - 1, -1);
                instr.end = new Location(range.end.line - 1, range.end.column - 1, -1);
                instr.hasLocation = true;
            } else {
                instr.hasLocation = false;
            }

            currentBB.instructions.add(instr);
        }

        List<BasicBlockInfo> finish() {
            if (hasCurrentBB) {
                if (currentBB.terminatorType.isEmpty()) {
                    currentBB.terminatorType = "return";
                }
                finishedBlocks.add(currentBB);
                currentBB = null;
                hasCurrentBB = false;
            }
            return finishedBlocks;
        }
    }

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

        List<FunctionCfgInfo> functions = parseCompilationUnit(cu, finalSourceFile);

        if (grpcPort > 0) {
            try {
                sendViaGrpc(functions, grpcPort, finalSourceFile);
            } catch (Exception e) {
                System.err.println("gRPC failed: " + e.getClass().getName() + ": " + e.getMessage());
                // Fall back to stdout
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

    private static List<FunctionCfgInfo> parseCompilationUnit(CompilationUnit cu, String sourceFile) {
        List<FunctionCfgInfo> functions = new ArrayList<>();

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
                FunctionCfgInfo info = new FunctionCfgInfo();
                info.name = method.getNameAsString();
                info.isMethod = true;
                info.className = className;
                info.sourceFile = sourceFile;
                info.returnType = method.getType().asString();
                info.isNative = method.isNative();
                info.localMethodSigs = new java.util.LinkedHashMap<>(localMethodSigs);

                if (method.getRange().isPresent()) {
                    info.startLine = method.getRange().get().begin.line - 1;
                }

                method.getParameters().forEach(p -> {
                    info.parameters.add(new String[]{p.getNameAsString(), p.getType().asString()});
                });

                StringBuilder params = new StringBuilder();
                for (int i = 0; i < info.parameters.size(); i++) {
                    if (i > 0) params.append(",");
                    params.append(info.parameters.get(i)[1]);
                }
                info.signature = fullClassName + "." + info.name + "(" + params + "):" + info.returnType;

                extractMethodCalls(method, info.calls, fullClassName, cls);

                extractAnnotations(method, info);

                if (method.getBody().isPresent()) {
                    buildCfg(method, info);
                }

                functions.add(info);
            });
        });

        return functions;
    }

    private static void sendViaGrpc(List<FunctionCfgInfo> functions, int grpcPort, String sourceFile) throws Exception {
        // In DAG mode, the worker connects, sends fragments immediately, and exits.
        // This is simpler than the full AunicWorker flow which waits for StartTask.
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

        // Send WorkerReady
        WorkerMessage readyMsg = WorkerMessage.newBuilder()
                .setWorkerId("java-cfg-worker")
                .setReady(WorkerReady.newBuilder()
                        .setEngineVersion("javaparser-0.1.0")
                        .setMaxConcurrrentTasks(1)
                        .build())
                .build();
        requestObserver.onNext(readyMsg);

        // Build and send GraphFragment
        String traceId = "java-" + sourceFile;
        List<com.aunic.Node> nodes = new ArrayList<>();
        List<Edge> edges = new ArrayList<>();

        for (FunctionCfgInfo func : functions) {
            // Function/method node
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
            }
            if (func.isNative) {
                funcNode.putAttributes("is_native", "true");
            }
            nodes.add(funcNode.build());

            // Parameter nodes
            for (int pi = 0; pi < func.parameters.size(); pi++) {
                nodes.add(com.aunic.Node.newBuilder()
                        .setId(func.signature + "#" + pi + ":" + func.parameters.get(pi)[1])
                        .setNodeType("parameter")
                        .putAttributes("name", func.parameters.get(pi)[0])
                        .build());
            }

            // CFG entry node
            String cfgEntryId = func.signature + "__cfg_entry";
            nodes.add(com.aunic.Node.newBuilder()
                    .setId(cfgEntryId)
                    .setNodeType("cfg_entry")
                    .putAttributes("function", func.signature)
                    .putAttributes("entry_bb", func.entryBB != null ? func.entryBB : "")
                    .build());

            // Basic block and instruction nodes
            for (BasicBlockInfo bb : func.blocks) {
                nodes.add(com.aunic.Node.newBuilder()
                        .setId(bb.id)
                        .setNodeType("basic_block")
                        .putAttributes("label", bb.label != null ? bb.label : "")
                        .putAttributes("function", func.signature)
                        .build());

                for (InstructionInfo instr : bb.instructions) {
                    com.aunic.Node.Builder instrNode = com.aunic.Node.newBuilder()
                            .setId(instr.id)
                            .setNodeType("instruction")
                            .putAttributes("kind", instr.kind != null ? instr.kind : "")
                            .putAttributes("text", instr.text != null ? instr.text : "");
                    if (instr.hasLocation) {
                        instrNode.putAttributes("start_line", String.valueOf(instr.start.line));
                        instrNode.putAttributes("start_column", String.valueOf(instr.start.column));
                        instrNode.putAttributes("end_line", String.valueOf(instr.end.line));
                        instrNode.putAttributes("end_column", String.valueOf(instr.end.column));
                    }
                    nodes.add(instrNode.build());
                }
            }
        }

        // Edges
        for (FunctionCfgInfo func : functions) {
            String cfgEntryId = func.signature + "__cfg_entry";

            edges.add(Edge.newBuilder()
                    .setFrom(func.signature).setTo(cfgEntryId)
                    .setRelation("contains").setConfidence("accurate")
                    .build());

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                edges.add(Edge.newBuilder()
                        .setFrom(func.signature)
                        .setTo(func.signature + "#" + pi + ":" + func.parameters.get(pi)[1])
                        .setRelation("parameter_to").setConfidence("accurate")
                        .build());
            }

            for (BasicBlockInfo bb : func.blocks) {
                edges.add(Edge.newBuilder()
                        .setFrom(cfgEntryId).setTo(bb.id)
                        .setRelation("contains").setConfidence("accurate")
                        .build());

                for (InstructionInfo instr : bb.instructions) {
                    edges.add(Edge.newBuilder()
                            .setFrom(bb.id).setTo(instr.id)
                            .setRelation("contains").setConfidence("accurate")
                            .build());

                    if ("call".equals(instr.kind)) {
                        edges.add(Edge.newBuilder()
                                .setFrom(instr.id).setTo(instr.text)
                                .setRelation("calls").setConfidence("may")
                                .build());
                    }
                }

                if ("jump".equals(bb.terminatorType)) {
                    edges.add(Edge.newBuilder()
                            .setFrom(bb.id).setTo(bb.terminatorJumpTarget)
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "unconditional")
                            .build());
                } else if ("branch".equals(bb.terminatorType)) {
                    edges.add(Edge.newBuilder()
                            .setFrom(bb.id).setTo(bb.terminatorTrueBB)
                            .setRelation("control_flow").setConfidence("accurate")
                            .putAttributes("branch", "true")
                            .putAttributes("condition", bb.terminatorCondition != null ? bb.terminatorCondition : "")
                            .build());
                    edges.add(Edge.newBuilder()
                            .setFrom(bb.id).setTo(bb.terminatorFalseBB)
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

        // Send the graph fragment
        WorkerMessage fragmentMsg = WorkerMessage.newBuilder()
                .setWorkerId("java-cfg-worker")
                .setFragment(GraphFragment.newBuilder()
                        .setTraceId(traceId)
                        .addAllNodes(nodes)
                        .addAllEdges(edges)
                        .build())
                .build();
        requestObserver.onNext(fragmentMsg);

        // Send TaskCompleted
        WorkerMessage completedMsg = WorkerMessage.newBuilder()
                .setWorkerId("java-cfg-worker")
                .setCompleted(TaskCompleted.newBuilder()
                        .setTraceId(traceId)
                        .setSuccess(true)
                        .setSimpleText("parsed " + sourceFile)
                        .build())
                .build();
        requestObserver.onNext(completedMsg);

        // Close the stream
        requestObserver.onCompleted();

        // Wait for server to acknowledge
        finishLatch.await(5, java.util.concurrent.TimeUnit.SECONDS);
        channel.shutdown();
    }

    private static void extractMethodCalls(MethodDeclaration method, List<String> calls, String fullClassName, ClassOrInterfaceDeclaration cls) {
        java.util.Map<String, String> localMethods = new java.util.LinkedHashMap<>();
        cls.findAll(MethodDeclaration.class).forEach(m -> {
            StringBuilder params = new StringBuilder();
            for (int i = 0; i < m.getParameters().size(); i++) {
                if (i > 0) params.append(",");
                params.append(m.getParameters().get(i).getType().asString());
            }
            String sig = fullClassName + "." + m.getNameAsString() + "(" + params + "):" + m.getType().asString();
            localMethods.put(m.getNameAsString(), sig);
        });

        method.findAll(MethodCallExpr.class).forEach(call -> {
            String callName = call.getNameAsString();
            if (localMethods.containsKey(callName)) {
                calls.add(localMethods.get(callName));
            } else {
                StringBuilder sb = new StringBuilder();
                sb.append(callName).append("(");
                for (int i = 0; i < call.getArguments().size(); i++) {
                    if (i > 0) sb.append(",");
                    sb.append("?");
                }
                sb.append(")");
                calls.add(sb.toString());
            }
        });
    }

    private static void extractAnnotations(MethodDeclaration method, FunctionCfgInfo info) {
        method.getAnnotations().forEach(annotation -> {
            AnnotationInfo annInfo = new AnnotationInfo(annotation.getNameAsString());

            if (annotation.isNormalAnnotationExpr()) {
                NormalAnnotationExpr normalAnn = annotation.asNormalAnnotationExpr();
                normalAnn.getPairs().forEach(pair -> {
                    annInfo.attributes.put(pair.getNameAsString(), pair.getValue().toString());
                });
            } else if (annotation.isSingleMemberAnnotationExpr()) {
                SingleMemberAnnotationExpr singleAnn = annotation.asSingleMemberAnnotationExpr();
                annInfo.attributes.put("value", singleAnn.getMemberValue().toString());
            }

            info.annotations.add(annInfo);
        });
    }

    private static void buildCfg(MethodDeclaration method, FunctionCfgInfo info) {
        CfgBuilder builder = new CfgBuilder(info.signature);

        builder.startBB("entry");
        info.entryBB = builder.currentBB().id;

        if (method.getBody().isPresent()) {
            processBlock(method.getBody().get(), builder, info);
        }

        info.blocks = builder.finish();
    }

    private static void processBlock(BlockStmt block, CfgBuilder builder, FunctionCfgInfo info) {
        for (Statement stmt : block.getStatements()) {
            processStatement(stmt, builder, info);
        }
    }

    private static void processStatement(Statement stmt, CfgBuilder builder, FunctionCfgInfo info) {
        if (stmt.isExpressionStmt()) {
            processExpressionStmt(stmt.asExpressionStmt(), builder, info);
        } else if (stmt.isReturnStmt()) {
            processReturnStmt(stmt.asReturnStmt(), builder, info);
        } else if (stmt.isIfStmt()) {
            processIfStmt(stmt.asIfStmt(), builder, info);
        } else if (stmt.isForStmt()) {
            processForStmt(stmt.asForStmt(), builder, info);
        } else if (stmt.isWhileStmt()) {
            processWhileStmt(stmt.asWhileStmt(), builder, info);
        } else if (stmt.isDoStmt()) {
            processDoStmt(stmt.asDoStmt(), builder, info);
        } else if (stmt.isForEachStmt()) {
            processForeachStmt(stmt.asForEachStmt(), builder, info);
        } else if (stmt.isBlockStmt()) {
            processBlock(stmt.asBlockStmt(), builder, info);
        } else if (stmt.isBreakStmt()) {
            builder.setTerminatorUnreachable();
            builder.startBB("after_break");
        } else if (stmt.isContinueStmt()) {
            builder.setTerminatorUnreachable();
            builder.startBB("after_continue");
        } else if (stmt.isTryStmt()) {
            processBlock(stmt.asTryStmt().getTryBlock(), builder, info);
        } else if (stmt.isSwitchStmt()) {
            processSwitchStmt(stmt.asSwitchStmt(), builder, info);
        } else if (stmt.isEmptyStmt()) {
        } else {
            String text = stmt.toString().trim();
            if (text.length() > 200) text = text.substring(0, 200);
            builder.addInstruction("other", text, stmt);
        }
    }

    private static void extractNestedCalls(Expression expr, CfgBuilder builder, FunctionCfgInfo info) {
        expr.findAll(MethodCallExpr.class).forEach(call -> {
            String target = call.getNameAsString();
            if (info.localMethodSigs.containsKey(target)) {
                target = info.localMethodSigs.get(target);
            }
            builder.addInstruction("call", target, call);
        });
    }

    private static void processExpressionStmt(ExpressionStmt stmt, CfgBuilder builder, FunctionCfgInfo info) {
        Expression expr = stmt.getExpression();

        if (expr.isMethodCallExpr()) {
            MethodCallExpr call = expr.asMethodCallExpr();
            call.getArguments().forEach(arg -> extractNestedCalls(arg, builder, info));
            String target = call.getNameAsString();
            if (info.localMethodSigs.containsKey(target)) {
                target = info.localMethodSigs.get(target);
            }
            builder.addInstruction("call", target, call);
        } else if (expr.isAssignExpr()) {
            AssignExpr assign = expr.asAssignExpr();
            extractNestedCalls(assign.getValue(), builder, info);
            String text = stmt.toString().trim();
            if (text.length() > 200) text = text.substring(0, 200);
            builder.addInstruction("assign", text, stmt);
        } else if (expr.isVariableDeclarationExpr()) {
            processVarDecl(expr.asVariableDeclarationExpr(), builder, info);
        } else {
            extractNestedCalls(expr, builder, info);
            String text = stmt.toString().trim();
            if (text.length() > 200) text = text.substring(0, 200);
            builder.addInstruction("other", text, stmt);
        }
    }

    private static void processVarDecl(VariableDeclarationExpr decl, CfgBuilder builder, FunctionCfgInfo info) {
        decl.getVariables().forEach(var -> {
            if (var.getInitializer().isPresent()) {
                extractNestedCalls(var.getInitializer().get(), builder, info);
            }
        });
        String text = decl.toString().trim();
        if (text.length() > 200) text = text.substring(0, 200);
        builder.addInstruction("assign", text, decl);
    }

    private static void processReturnStmt(ReturnStmt stmt, CfgBuilder builder, FunctionCfgInfo info) {
        if (stmt.getExpression().isPresent()) {
            extractNestedCalls(stmt.getExpression().get(), builder, info);
        }
        String text = stmt.toString().trim();
        builder.addInstruction("return", text, stmt);
        builder.setTerminatorReturn();
        builder.startBB("after_return");
    }

    private static void processIfStmt(IfStmt ifStmt, CfgBuilder builder, FunctionCfgInfo info) {
        Expression condition = ifStmt.getCondition();
        extractNestedCalls(condition, builder, info);

        String condText = condition.toString().trim();
        if (condText.length() > 200) condText = condText.substring(0, 200);
        builder.addInstruction("condition", condText, condition);

        String thenBBId = builder.nextBBId("if_then");
        String mergeBBId = builder.nextBBId("if_merge");

        boolean hasElse = ifStmt.getElseStmt().isPresent();
        String elseBBId = hasElse ? builder.nextBBId("if_else") : mergeBBId;

        builder.setTerminatorBranch(condText, thenBBId, elseBBId);

        builder.startBB("if_then");
        builder.currentBB().id = thenBBId;

        Statement thenBody = ifStmt.getThenStmt();
        if (thenBody.isBlockStmt()) {
            processBlock(thenBody.asBlockStmt(), builder, info);
        } else {
            processStatement(thenBody, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(mergeBBId);
        }
        builder.startBB("if_then_end");

        if (hasElse) {
            builder.currentBB().id = elseBBId;
            Statement elseBody = ifStmt.getElseStmt().get();
            if (elseBody.isBlockStmt()) {
                processBlock(elseBody.asBlockStmt(), builder, info);
            } else {
                processStatement(elseBody, builder, info);
            }
            if (builder.currentBB().terminatorType.isEmpty()) {
                builder.setTerminatorJump(mergeBBId);
            }
            builder.startBB("if_else_end");
        }

        builder.currentBB().id = mergeBBId;
    }

    private static void processForStmt(ForStmt forStmt, CfgBuilder builder, FunctionCfgInfo info) {
        if (!forStmt.getInitialization().isEmpty()) {
            forStmt.getInitialization().forEach(init -> {
                if (init.isVariableDeclarationExpr()) {
                    processVarDecl(init.asVariableDeclarationExpr(), builder, info);
                } else if (init.isAssignExpr()) {
                    extractNestedCalls(init.asAssignExpr().getValue(), builder, info);
                    String text = init.toString().trim();
                    builder.addInstruction("assign", text, init);
                }
            });
        }

        String headerBBId = builder.nextBBId("for_header");
        String bodyBBId = builder.nextBBId("for_body");
        String updateBBId = builder.nextBBId("for_update");
        String exitBBId = builder.nextBBId("for_exit");

        builder.setTerminatorJump(headerBBId);

        builder.startBB("for_header");
        builder.currentBB().id = headerBBId;

        if (forStmt.getCompare().isPresent()) {
            Expression cond = forStmt.getCompare().get();
            extractNestedCalls(cond, builder, info);
            String condText = cond.toString().trim();
            builder.addInstruction("condition", condText, cond);
            builder.setTerminatorBranch(condText, bodyBBId, exitBBId);
        } else {
            builder.setTerminatorJump(bodyBBId);
        }

        builder.startBB("for_body");
        builder.currentBB().id = bodyBBId;

        Statement body = forStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(updateBBId);
        }

        builder.startBB("for_update");
        builder.currentBB().id = updateBBId;

        if (!forStmt.getUpdate().isEmpty()) {
            forStmt.getUpdate().forEach(upd -> {
                String text = upd.toString().trim();
                builder.addInstruction("other", text, upd);
            });
        }

        builder.setTerminatorJump(headerBBId);

        builder.startBB("for_exit");
        builder.currentBB().id = exitBBId;
    }

    private static void processWhileStmt(WhileStmt whileStmt, CfgBuilder builder, FunctionCfgInfo info) {
        String headerBBId = builder.nextBBId("while_header");
        String bodyBBId = builder.nextBBId("while_body");
        String exitBBId = builder.nextBBId("while_exit");

        builder.setTerminatorJump(headerBBId);

        builder.startBB("while_header");
        builder.currentBB().id = headerBBId;

        Expression cond = whileStmt.getCondition();
        extractNestedCalls(cond, builder, info);
        String condText = cond.toString().trim();
        builder.addInstruction("condition", condText, cond);
        builder.setTerminatorBranch(condText, bodyBBId, exitBBId);

        builder.startBB("while_body");
        builder.currentBB().id = bodyBBId;

        Statement body = whileStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(headerBBId);
        }

        builder.startBB("while_exit");
        builder.currentBB().id = exitBBId;
    }

    private static void processDoStmt(DoStmt doStmt, CfgBuilder builder, FunctionCfgInfo info) {
        String bodyBBId = builder.nextBBId("do_body");
        String condBBId = builder.nextBBId("do_cond");
        String exitBBId = builder.nextBBId("do_exit");

        builder.setTerminatorJump(bodyBBId);

        builder.startBB("do_body");
        builder.currentBB().id = bodyBBId;

        Statement body = doStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(condBBId);
        }

        builder.startBB("do_cond");
        builder.currentBB().id = condBBId;

        Expression cond = doStmt.getCondition();
        extractNestedCalls(cond, builder, info);
        String condText = cond.toString().trim();
        builder.addInstruction("condition", condText, cond);
        builder.setTerminatorBranch(condText, bodyBBId, exitBBId);

        builder.startBB("do_exit");
        builder.currentBB().id = exitBBId;
    }

    private static void processForeachStmt(ForEachStmt foreachStmt, CfgBuilder builder, FunctionCfgInfo info) {
        String headerBBId = builder.nextBBId("foreach_header");
        String bodyBBId = builder.nextBBId("foreach_body");
        String exitBBId = builder.nextBBId("foreach_exit");

        String varText = foreachStmt.getVariable().toString().trim();
        builder.addInstruction("assign", varText, foreachStmt.getVariable());

        builder.setTerminatorJump(headerBBId);

        builder.startBB("foreach_header");
        builder.currentBB().id = headerBBId;
        builder.addInstruction("condition", "hasNext()", foreachStmt.getIterable());
        builder.setTerminatorBranch("hasNext()", bodyBBId, exitBBId);

        builder.startBB("foreach_body");
        builder.currentBB().id = bodyBBId;

        Statement body = foreachStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(headerBBId);
        }

        builder.startBB("foreach_exit");
        builder.currentBB().id = exitBBId;
    }

    private static void processSwitchStmt(SwitchStmt switchStmt, CfgBuilder builder, FunctionCfgInfo info) {
        Expression selector = switchStmt.getSelector();
        extractNestedCalls(selector, builder, info);
        String selectorText = selector.toString().trim();
        builder.addInstruction("condition", selectorText, selector);

        for (SwitchEntry entry : switchStmt.getEntries()) {
            String caseBBId = builder.nextBBId("switch_case");
            builder.setTerminatorJump(caseBBId);

            builder.startBB("switch_case");
            builder.currentBB().id = caseBBId;

            for (Statement s : entry.getStatements()) {
                processStatement(s, builder, info);
            }
        }

        String exitBBId = builder.nextBBId("switch_exit");
        builder.startBB("switch_exit");
        builder.currentBB().id = exitBBId;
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

    private static String outputJson(List<FunctionCfgInfo> functions) {
        StringBuilder ss = new StringBuilder();
        ss.append("{\"nodes\":[");

        boolean firstNode = true;

        for (FunctionCfgInfo func : functions) {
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
            }
            if (func.isNative) {
                ss.append(",\"is_native\":true");
            }

            if (!func.annotations.isEmpty()) {
                ss.append(",\"annotations\":[");
                boolean firstAnn = true;
                for (AnnotationInfo ann : func.annotations) {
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
                ss.append(",{\"id\":\"").append(escapeJson(func.signature + "#" + pi + ":" + func.parameters.get(pi)[1])).append("\"");
                ss.append(",\"type\":\"parameter\"");
                ss.append(",\"name\":\"").append(escapeJson(func.parameters.get(pi)[0])).append("\"");
                ss.append("}");
            }

            String cfgEntryId = func.signature + "__cfg_entry";
            ss.append(",{\"id\":\"").append(escapeJson(cfgEntryId)).append("\"");
            ss.append(",\"type\":\"cfg_entry\"");
            ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
            ss.append(",\"entry_bb\":\"").append(escapeJson(func.entryBB)).append("\"");
            ss.append("}");

            for (BasicBlockInfo bb : func.blocks) {
                ss.append(",{\"id\":\"").append(escapeJson(bb.id)).append("\"");
                ss.append(",\"type\":\"basic_block\"");
                ss.append(",\"label\":\"").append(escapeJson(bb.label)).append("\"");
                ss.append(",\"function\":\"").append(escapeJson(func.signature)).append("\"");
                ss.append("}");

                for (InstructionInfo instr : bb.instructions) {
                    ss.append(",{\"id\":\"").append(escapeJson(instr.id)).append("\"");
                    ss.append(",\"type\":\"instruction\"");
                    ss.append(",\"kind\":\"").append(escapeJson(instr.kind)).append("\"");
                    ss.append(",\"text\":\"").append(escapeJson(instr.text)).append("\"");
                    if (instr.hasLocation) {
                        ss.append(",\"start_line\":").append(instr.start.line);
                        ss.append(",\"start_column\":").append(instr.start.column);
                        ss.append(",\"end_line\":").append(instr.end.line);
                        ss.append(",\"end_column\":").append(instr.end.column);
                    }
                    ss.append("}");
                }
            }
        }

        ss.append("],\"edges\":[");

        boolean firstEdge = true;

        for (FunctionCfgInfo func : functions) {
            String cfgEntryId = func.signature + "__cfg_entry";

            if (!firstEdge) ss.append(",");
            firstEdge = false;
            ss.append("{\"from\":\"").append(escapeJson(func.signature)).append("\"");
            ss.append(",\"to\":\"").append(escapeJson(cfgEntryId)).append("\"");
            ss.append(",\"relation\":\"contains\"");
            ss.append(",\"confidence\":\"accurate\"");
            ss.append("}");

            for (int pi = 0; pi < func.parameters.size(); pi++) {
                if (!firstEdge) ss.append(",");
                firstEdge = false;
                ss.append("{\"from\":\"").append(escapeJson(func.signature)).append("\"");
                ss.append(",\"to\":\"").append(escapeJson(func.signature + "#" + pi + ":" + func.parameters.get(pi)[1])).append("\"");
                ss.append(",\"relation\":\"parameter_to\"");
                ss.append(",\"confidence\":\"accurate\"");
                ss.append("}");
            }

            for (BasicBlockInfo bb : func.blocks) {
                if (!firstEdge) ss.append(",");
                firstEdge = false;
                ss.append("{\"from\":\"").append(escapeJson(cfgEntryId)).append("\"");
                ss.append(",\"to\":\"").append(escapeJson(bb.id)).append("\"");
                ss.append(",\"relation\":\"contains\"");
                ss.append(",\"confidence\":\"accurate\"");
                ss.append("}");

                for (InstructionInfo instr : bb.instructions) {
                    if (!firstEdge) ss.append(",");
                    firstEdge = false;
                    ss.append("{\"from\":\"").append(escapeJson(bb.id)).append("\"");
                    ss.append(",\"to\":\"").append(escapeJson(instr.id)).append("\"");
                    ss.append(",\"relation\":\"contains\"");
                    ss.append(",\"confidence\":\"accurate\"");
                    ss.append("}");

                    if ("call".equals(instr.kind)) {
                        if (!firstEdge) ss.append(",");
                        firstEdge = false;
                        ss.append("{\"from\":\"").append(escapeJson(instr.id)).append("\"");
                        ss.append(",\"to\":\"").append(escapeJson(instr.text)).append("\"");
                        ss.append(",\"relation\":\"calls\"");
                        ss.append(",\"confidence\":\"may\"");
                        ss.append("}");
                    }
                }

                if ("jump".equals(bb.terminatorType)) {
                    if (!firstEdge) ss.append(",");
                    firstEdge = false;
                    ss.append("{\"from\":\"").append(escapeJson(bb.id)).append("\"");
                    ss.append(",\"to\":\"").append(escapeJson(bb.terminatorJumpTarget)).append("\"");
                    ss.append(",\"relation\":\"control_flow\"");
                    ss.append(",\"confidence\":\"accurate\"");
                    ss.append(",\"branch\":\"unconditional\"");
                    ss.append("}");
                } else if ("branch".equals(bb.terminatorType)) {
                    if (!firstEdge) ss.append(",");
                    firstEdge = false;
                    ss.append("{\"from\":\"").append(escapeJson(bb.id)).append("\"");
                    ss.append(",\"to\":\"").append(escapeJson(bb.terminatorTrueBB)).append("\"");
                    ss.append(",\"relation\":\"control_flow\"");
                    ss.append(",\"confidence\":\"accurate\"");
                    ss.append(",\"branch\":\"true\"");
                    ss.append(",\"condition\":\"").append(escapeJson(bb.terminatorCondition)).append("\"");
                    ss.append("}");

                    if (!firstEdge) ss.append(",");
                    firstEdge = false;
                    ss.append("{\"from\":\"").append(escapeJson(bb.id)).append("\"");
                    ss.append(",\"to\":\"").append(escapeJson(bb.terminatorFalseBB)).append("\"");
                    ss.append(",\"relation\":\"control_flow\"");
                    ss.append(",\"confidence\":\"accurate\"");
                    ss.append(",\"branch\":\"false\"");
                    ss.append(",\"condition\":\"").append(escapeJson(bb.terminatorCondition)).append("\"");
                    ss.append("}");
                }
            }

            for (String call : func.calls) {
                if (!firstEdge) ss.append(",");
                firstEdge = false;
                ss.append("{\"from\":\"").append(escapeJson(func.signature)).append("\"");
                ss.append(",\"to\":\"").append(escapeJson(call)).append("\"");
                ss.append(",\"relation\":\"calls\"");
                ss.append(",\"confidence\":\"may\"");
                ss.append("}");
            }
        }

        ss.append("]}");
        return ss.toString();
    }
}
