package com.example.taie;

import com.aunic.TaskCompleted;
import com.aunic.GraphFragment;
import com.aunic.Node;
import com.aunic.Edge;
import com.aunic.worker.AunicWorker;
import com.aunic.worker.TaskHandler;
import com.aunic.worker.TaskContext;

import pascal.taie.Main;
import pascal.taie.World;
import pascal.taie.ir.IR;
import pascal.taie.ir.exp.InvokeDynamic;
import pascal.taie.ir.exp.InvokeExp;
import pascal.taie.ir.stmt.Invoke;
import pascal.taie.language.classes.JClass;
import pascal.taie.language.classes.JMethod;

import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public class TaieWorker {

    private static final boolean DEBUG = Boolean.getBoolean("taie.worker.debug");
    private static final int FRAGMENT_BATCH_SIZE = 3;
    private static final ExecutorService analysisExecutor = Executors.newCachedThreadPool();

    private static void debug(String msg) {
        if (DEBUG) {
            System.err.println("[DEBUG] " + msg);
            System.err.flush();
        }
    }

    private static void sendFragmentBatched(AunicWorker worker, String traceId, List<Node> nodes, List<Edge> edges) {
        for (int i = 0; i < nodes.size(); i += FRAGMENT_BATCH_SIZE) {
            int end = Math.min(i + FRAGMENT_BATCH_SIZE, nodes.size());
            List<Node> batch = nodes.subList(i, end);
            worker.sendGraphFragment(traceId, new ArrayList<>(batch), new ArrayList<>());
            debug("Sent node fragment " + (i / FRAGMENT_BATCH_SIZE + 1) + ": " + batch.size() + " nodes");
        }
        for (int i = 0; i < edges.size(); i += FRAGMENT_BATCH_SIZE) {
            int end = Math.min(i + FRAGMENT_BATCH_SIZE, edges.size());
            List<Edge> batch = edges.subList(i, end);
            worker.sendGraphFragment(traceId, new ArrayList<>(), new ArrayList<>(batch));
            debug("Sent edge fragment " + (i / FRAGMENT_BATCH_SIZE + 1) + ": " + batch.size() + " edges");
        }
    }

    public static void main(String[] args) throws Exception {
        debug("TaieWorker starting with args: " + String.join(", ", args));

        AunicWorker.WorkerConfig config = AunicWorker.WorkerConfig.fromArgs(args, "taie-worker");

        AunicWorker worker = new AunicWorker(config.workerId, config.port, config.logDir)
            .addHandler(new AnalyzeJarHandler())
            .addHandler(new BuildCallGraphHandler())
            .addHandler(new ListMethodsHandler());

        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            debug("Shutdown hook triggered");
            worker.shutdown();
            analysisExecutor.shutdown();
        }));

        worker.start();
    }

    static class AnalyzeJarHandler implements TaskHandler {
        @Override
        public boolean canHandle(String interactionType) {
            return "analyzeJar".equals(interactionType);
        }

        @Override
        public TaskCompleted.Builder handle(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
            String jarPath = parameters.getOrDefault("jar_path", parameters.get("path"));
            if (jarPath == null) {
                return TaskCompleted.newBuilder()
                        .setSuccess(false)
                        .setErrorMessage("Missing parameter: jar_path");
            }

            context.logInfo("Analyzing JAR: " + jarPath);

            File jarFile = new File(jarPath);
            if (!jarFile.exists()) {
                return TaskCompleted.newBuilder()
                        .setSuccess(false)
                        .setErrorMessage("JAR file not found: " + jarPath);
            }

            try {
                String[] taieArgs = {
                    "-acp", jarPath,
                    "-pp",
                    "-ap",
                    "-m", "com.example.graph.Main",
                    "--pre-build-ir"
                };

                context.logInfo("Running Tai-e with args: " + String.join(" ", taieArgs));

                CompletableFuture<TaskCompleted.Builder> future = CompletableFuture.supplyAsync(() -> {
                    try {
                        Main.buildWorld(taieArgs);
                    } catch (Exception e) {
                        debug("Main.buildWorld() failed: " + e.getMessage());
                        return TaskCompleted.newBuilder()
                                .setSuccess(false)
                                .setErrorMessage("Main.buildWorld() failed: " + e.getMessage());
                    }

                    World world = World.get();
                    if (world == null) {
                        return TaskCompleted.newBuilder()
                                .setSuccess(false)
                                .setErrorMessage("Analysis completed but World is null");
                    }

                    int classCount = world.getClassHierarchy().applicationClasses().toList().size();
                    return TaskCompleted.newBuilder()
                            .setSuccess(true)
                            .setSimpleText("Analyzed " + classCount + " classes");
                }, analysisExecutor);

                return future.join();
            } catch (Exception e) {
                context.logError("Analysis failed: " + e.getMessage());
                return TaskCompleted.newBuilder()
                        .setSuccess(false)
                        .setErrorMessage("Analysis failed: " + e.getMessage());
            }
        }
    }

    static class BuildCallGraphHandler implements TaskHandler {
        @Override
        public boolean canHandle(String interactionType) {
            return "buildCallGraph".equals(interactionType);
        }

        @Override
        public TaskCompleted.Builder handle(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
            context.logInfo("Building call graph...");

            try {
                World world = World.get();
                if (world == null) {
                    return TaskCompleted.newBuilder()
                            .setSuccess(false)
                            .setErrorMessage("No analysis result. Run analyzeJar first.");
                }

                ArrayList<Node> protoNodes = new ArrayList<>();
                ArrayList<Edge> protoEdges = new ArrayList<>();
                HashMap<String, String> nodeAttributes = new HashMap<>();
                nodeAttributes.put("tool", "Tai-e");
                nodeAttributes.put("tool_version", "0.5.4");

                for (JClass jClass : world.getClassHierarchy().applicationClasses().toList()) {
                    for (JMethod method : jClass.getDeclaredMethods()) {
                        String methodSig = method.toString();

                        protoNodes.add(Node.newBuilder()
                                .setId(methodSig)
                                .setNodeType("method")
                                .putAllAttributes(nodeAttributes)
                                .build());

                        IR ir = method.getIR();
                        if (ir != null) {
                            for (Invoke invoke : ir.invokes(true).toList()) {
                                InvokeExp invokeExp = invoke.getInvokeExp();
                                if (invokeExp instanceof InvokeDynamic) {
                                    continue;
                                }
                                try {
                                    JMethod callee = invokeExp.getMethodRef().resolve();
                                    if (callee != null) {
                                        HashMap<String, String> edgeAttrs = new HashMap<>();
                                        edgeAttrs.put("tool", "Tai-e");
                                        edgeAttrs.put("tool_version", "0.5.4");

                                        protoEdges.add(Edge.newBuilder()
                                                .setFrom(methodSig)
                                                .setTo(callee.toString())
                                                .setRelation("calls")
                                                .setConfidence("accurate")
                                                .putAllAttributes(edgeAttrs)
                                                .build());
                                    }
                                } catch (Exception e) {
                                    debug("Failed to resolve callee in " + methodSig + ": " + e.getMessage());
                                }
                            }
                        }
                    }
                }

                sendFragmentBatched((AunicWorker) context.getWorker(), traceId, protoNodes, protoEdges);

                return TaskCompleted.newBuilder()
                        .setSuccess(true)
                        .setSimpleText("Call graph: " + protoNodes.size() + " nodes, " + protoEdges.size() + " edges");
            } catch (Exception e) {
                context.logError("Build call graph failed: " + e.getMessage());
                return TaskCompleted.newBuilder()
                        .setSuccess(false)
                        .setErrorMessage("Build call graph failed: " + e.getMessage());
            }
        }
    }

    static class ListMethodsHandler implements TaskHandler {
        @Override
        public boolean canHandle(String interactionType) {
            return "listMethods".equals(interactionType);
        }

        @Override
        public TaskCompleted.Builder handle(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
            context.logInfo("Listing methods...");

            try {
                World world = World.get();
                if (world == null) {
                    return TaskCompleted.newBuilder()
                            .setSuccess(false)
                            .setErrorMessage("No analysis result. Run analyzeJar first.");
                }

                ArrayList<Node> protoNodes = new ArrayList<>();
                HashMap<String, String> nodeAttributes = new HashMap<>();
                nodeAttributes.put("tool", "Tai-e");
                nodeAttributes.put("tool_version", "0.5.4");

                ArrayList<String> methodNames = new ArrayList<>();
                for (JClass jClass : world.getClassHierarchy().applicationClasses().toList()) {
                    for (JMethod method : jClass.getDeclaredMethods()) {
                        String methodSig = method.toString();
                        methodNames.add(methodSig);

                        protoNodes.add(Node.newBuilder()
                                .setId(methodSig)
                                .setNodeType("method")
                                .putAllAttributes(nodeAttributes)
                                .build());
                    }
                }

                sendFragmentBatched((AunicWorker) context.getWorker(), traceId, protoNodes, new ArrayList<>());

                return TaskCompleted.newBuilder()
                        .setSuccess(true)
                        .setSimpleText("Found " + methodNames.size() + " methods");
            } catch (Exception e) {
                context.logError("List methods failed: " + e.getMessage());
                return TaskCompleted.newBuilder()
                        .setSuccess(false)
                        .setErrorMessage("List methods failed: " + e.getMessage());
            }
        }
    }
}
