package com.aunic.worker;

import io.grpc.ManagedChannel;
import io.grpc.ManagedChannelBuilder;
import io.grpc.stub.StreamObserver;

import com.aunic.WorkerMessage;
import com.aunic.OrchestrationMessage;
import com.aunic.WorkerReady;
import com.aunic.TaskCompleted;
import com.aunic.TaskYield;
import com.aunic.GraphFragment;
import com.aunic.Node;
import com.aunic.Edge;
import com.aunic.WorkerLog;
import com.aunic.StartTaskCommand;
import com.aunic.ResumeTaskCommand;
import com.aunic.ShutdownCommand;
import com.aunic.AnalysisOrchestratorGrpc;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;

public class AunicWorker {
    protected final String workerId;
    protected final String host;
    protected final int port;
    protected final WorkerLogger logger;
    protected final List<TaskHandler> handlers;

    private static final boolean DEBUG = Boolean.getBoolean("aunic.worker.debug");

    private ManagedChannel channel;
    private AnalysisOrchestratorGrpc.AnalysisOrchestratorStub stub;
    private StreamObserver<WorkerMessage> requestObserver;
    private volatile boolean running = false;

    public AunicWorker(String workerId, String host, int port, String logDir) {
        this.workerId = workerId;
        this.host = host;
        this.port = port;
        this.logger = new WorkerLogger(workerId, logDir);
        this.handlers = new ArrayList<>();
    }

    public AunicWorker(String workerId, int port, String logDir) {
        this(workerId, "127.0.0.1", port, logDir);
    }

    public AunicWorker addHandler(TaskHandler handler) {
        this.handlers.add(handler);
        return this;
    }

    protected String getEngineVersion() {
        return "auni-java-1.0.0";
    }

    protected int getMaxConcurrentTasks() {
        return 1;
    }

    public static class WorkerConfig {
        public String workerId;
        public String host = "127.0.0.1";
        public int port = 50051;
        public String logDir = "./logs";

        public static WorkerConfig fromArgs(String[] args, String defaultWorkerId) {
            WorkerConfig config = new WorkerConfig();
            config.workerId = defaultWorkerId;

            for (String arg : args) {
                if (arg.startsWith("--port=")) {
                    config.port = Integer.parseInt(arg.substring("--port=".length()));
                } else if (arg.startsWith("--host=")) {
                    config.host = arg.substring("--host=".length());
                } else if (arg.startsWith("--worker-id=")) {
                    config.workerId = arg.substring("--worker-id=".length());
                } else if (arg.startsWith("--log-dir=")) {
                    config.logDir = arg.substring("--log-dir=".length());
                }
            }

            return config;
        }
    }

    public void start() throws InterruptedException {
        running = true;

        logger.info("Starting worker: " + workerId + " connecting to " + host + ":" + port);

        channel = ManagedChannelBuilder.forAddress(host, port)
                .usePlaintext()
                .build();
        stub = AnalysisOrchestratorGrpc.newStub(channel);

        CountDownLatch finishLatch = new CountDownLatch(1);

        StreamObserver<OrchestrationMessage> responseObserver = new StreamObserver<OrchestrationMessage>() {
            @Override
            public void onNext(OrchestrationMessage message) {
                String traceId = message.getTraceId();

                if (message.hasStartTask()) {
                    StartTaskCommand cmd = message.getStartTask();
                    logger.info("StartTask: " + cmd.getInteractionType() + ", params: " + cmd.getParametersMap());
                    handleStartTask(traceId, cmd);

                } else if (message.hasResumeTask()) {
                    ResumeTaskCommand cmd = message.getResumeTask();
                    logger.info("ResumeTask: " + cmd.getTargetFunction());
                    handleResumeTask(traceId, cmd);

                } else if (message.hasShutdown()) {
                    ShutdownCommand cmd = message.getShutdown();
                    logger.info("Shutdown: " + cmd.getReason());
                    finishLatch.countDown();
                }
            }

            @Override
            public void onError(Throwable t) {
                logger.error("gRPC error", t);
                running = false;
                finishLatch.countDown();
            }

            @Override
            public void onCompleted() {
                logger.info("Server completed connection");
                running = false;
                finishLatch.countDown();
            }
        };

        requestObserver = stub.connectWorker(responseObserver);

        WorkerMessage readyMsg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setReady(WorkerReady.newBuilder()
                        .setEngineVersion(getEngineVersion())
                        .setMaxConcurrrentTasks(getMaxConcurrentTasks())
                        .build())
                .build();
        requestObserver.onNext(readyMsg);
        logger.info("Sent ready message");

        finishLatch.await();
    }

    private void handleStartTask(String traceId, StartTaskCommand cmd) {
        try {
            TaskContext context = new TaskContext(this, traceId, logger);
            TaskCompleted.Builder resultBuilder = dispatchTask(traceId, cmd.getInteractionType(), cmd.getParametersMap(), context);
            sendCompleted(traceId, resultBuilder);
        } catch (Exception e) {
            logger.error("Task execution failed", e);
            sendLog(WorkerLog.LogLevel.ERROR, "Task failed: " + e.getMessage());
            sendCompleted(traceId, TaskCompleted.newBuilder()
                    .setSuccess(false)
                    .setErrorMessage("ERROR: " + e.getMessage()));
        }
    }

    private TaskCompleted.Builder dispatchTask(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
        for (TaskHandler handler : handlers) {
            if (handler.canHandle(interactionType)) {
                return handler.handle(traceId, interactionType, parameters, context);
            }
        }

        return handleTask(traceId, interactionType, parameters, context);
    }

    protected TaskCompleted.Builder handleTask(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
        context.getLogger().warn("No handler found for interaction: " + interactionType);
        return TaskCompleted.newBuilder()
                .setSuccess(false)
                .setErrorMessage("UNKNOWN_INTERACTION: " + interactionType);
    }

    private void handleResumeTask(String traceId, ResumeTaskCommand cmd) {
        logger.info("ResumeTask not implemented for: " + cmd.getTargetFunction());
        sendCompleted(traceId, TaskCompleted.newBuilder()
                .setSuccess(false)
                .setErrorMessage("RESUME_NOT_IMPLEMENTED"));
    }

    protected void sendCompleted(String traceId, TaskCompleted.Builder resultBuilder) {
        if (!running || requestObserver == null) {
            return;
        }

        WorkerMessage msg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setCompleted(resultBuilder.setTraceId(traceId).build())
                .build();
        requestObserver.onNext(msg);
        logger.info("Sent completed message, trace_id: " + traceId);
    }

    public void sendGraphFragment(String traceId, List<Node> nodes, List<Edge> edges) {
        if (!running || requestObserver == null) return;

        WorkerMessage msg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setFragment(GraphFragment.newBuilder()
                        .setTraceId(traceId)
                        .addAllNodes(nodes)
                        .addAllEdges(edges)
                        .build())
                .build();
        requestObserver.onNext(msg);
        logger.info("Sent graph fragment, trace_id: " + traceId + ", nodes: " + nodes.size() + ", edges: " + edges.size());
    }

    protected void sendYield(String traceId, String currentFunction, String yieldReason) {
        if (!running || requestObserver == null) return;

        WorkerMessage msg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setYield(TaskYield.newBuilder()
                        .setTraceId(traceId)
                        .setCurrentFunction(currentFunction)
                        .setYieldReason(yieldReason)
                        .build())
                .build();
        requestObserver.onNext(msg);
        logger.info("Sent yield message, trace_id: " + traceId + ", reason: " + yieldReason);
    }

    protected void sendLog(WorkerLog.LogLevel level, String message) {
        if (!running || requestObserver == null) return;

        WorkerMessage msg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setLog(WorkerLog.newBuilder()
                        .setLevel(level)
                        .setMessage(message)
                        .build())
                .build();
        requestObserver.onNext(msg);
    }

    public void shutdown() {
        running = false;
        logger.info("Shutting down worker: " + workerId);

        if (requestObserver != null) {
            requestObserver.onCompleted();
        }
        if (channel != null) {
            channel.shutdown();
        }
    }

    public boolean isRunning() {
        return running;
    }
}
