package com.aunic.cfg;

import com.aunic.cfg.adapter.GrpcAdapter;
import com.aunic.cfg.adapter.JsonAdapter;
import com.aunic.cfg.ir.Graph;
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

            Graph graph = new GraphBuilder().build(cu, sourceFile);

            logger.info("Parsed " + sourceFile + ": " + graph.getNodeCount() + " nodes, " + graph.getEdgeCount() + " edges");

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

            GraphFragment fragment = GrpcAdapter.toFragment(graph);
            WorkerMessage fragmentMsg = WorkerMessage.newBuilder()
                    .setWorkerId(workerId)
                    .setFragment(fragment.toBuilder().setTraceId(traceId).build())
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

            Graph graph = new GraphBuilder().build(cu, sourceFile);

            sendGraphFragment(traceId, graph);

            return TaskCompleted.newBuilder()
                    .setSuccess(true)
                    .setSimpleText("parsed " + sourceFile + ", " + graph.getNodeCount() + " nodes, " + graph.getEdgeCount() + " edges");

        } catch (Exception e) {
            context.logError("Failed to parse Java file: " + e.getMessage());
            return TaskCompleted.newBuilder()
                    .setSuccess(false)
                    .setErrorMessage("Parse error: " + e.getMessage());
        }
    }

    private void sendGraphFragment(String traceId, Graph graph) {
        GraphFragment fragment = GrpcAdapter.toFragment(graph);
        sendGraphFragment(traceId, fragment.getNodesList(), fragment.getEdgesList());
    }

    public static void main(String[] args) throws Exception {
        System.err.println("[JAVA-CFG-WORKER-DEBUG] main: argc=" + args.length);
        for (int i = 0; i < args.length; i++) {
            System.err.println("[JAVA-CFG-WORKER-DEBUG] main: argv[" + i + "]=" + args[i]);
        }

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
                System.err.println("[JAVA-CFG-WORKER-DEBUG] main: parsed --grpc-port=" + grpcPort);
            } else if (args[i].startsWith("--port=")) {
                grpcPort = Integer.parseInt(args[i].substring("--port=".length()));
                System.err.println("[JAVA-CFG-WORKER-DEBUG] main: parsed --port=" + grpcPort);
            } else if (args[i].startsWith("--worker-id=")) {
                workerId = args[i].substring("--worker-id=".length());
            } else if (args[i].startsWith("--log-dir=")) {
                logDir = args[i].substring("--log-dir=".length());
            } else if (!args[i].startsWith("-")) {
                sourceFile = args[i];
            }
        }

        System.err.println("[JAVA-CFG-WORKER-DEBUG] main: parsed grpcPort=" + grpcPort + ", sourceFile=" + sourceFile + ", workerId=" + workerId + ", logDir=" + logDir);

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

            Graph graph = new GraphBuilder().build(cu, finalSourceFile);
            String json = JsonAdapter.toJson(graph);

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
}