package com.aunic.worker;

import io.grpc.ManagedChannel;
import io.grpc.ManagedChannelBuilder;
import io.grpc.stub.StreamObserver;

import com.aunic.WorkerMessage;
import com.aunic.OrchestrationMessage;
import com.aunic.WorkerReady;
import com.aunic.TaskCompleted;
import com.aunic.TaskYield;
import com.aunic.WorkerLog;
import com.aunic.StartTaskCommand;
import com.aunic.ResumeTaskCommand;
import com.aunic.ShutdownCommand;
import com.aunic.AnalysisOrchestratorGrpc;

import java.util.List;
import java.util.concurrent.CountDownLatch;

public abstract class AunicWorker {
    protected final String workerId;
    protected final String host;
    protected final int port;
    protected final WorkerLogger logger;
    
    private ManagedChannel channel;
    private AnalysisOrchestratorGrpc.AnalysisOrchestratorStub stub;
    private StreamObserver<WorkerMessage> requestObserver;
    private volatile boolean running = false;

    public AunicWorker(String workerId, String host, int port, String logDir) {
        this.workerId = workerId;
        this.host = host;
        this.port = port;
        this.logger = new WorkerLogger(workerId, logDir);
    }

    public AunicWorker(String workerId, int port, String logDir) {
        this(workerId, "127.0.0.1", port, logDir);
    }

    protected abstract String getEngineVersion();
    
    protected abstract int getMaxConcurrentTasks();
    
    protected abstract TaskResult handleTask(String traceId, String functionSignature, String projectPath);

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
                logger.debug("Received orchestration message, trace_id: " + traceId);
                
                if (message.hasStartTask()) {
                    StartTaskCommand cmd = message.getStartTask();
                    logger.info("StartTask: " + cmd.getFunctionSignature() + ", project: " + cmd.getProjectPath());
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
            TaskResult result = handleTask(traceId, cmd.getFunctionSignature(), cmd.getProjectPath());
            
            if (result.isCompleted()) {
                sendCompleted(traceId, result.getResult());
            } else if (result.isYielded()) {
                sendYield(traceId, result.getCurrentFunction(), result.getYieldReason());
            }
        } catch (Exception e) {
            logger.error("Task execution failed", e);
            sendLog(WorkerLog.LogLevel.ERROR, "Task failed: " + e.getMessage());
            sendCompleted(traceId, "ERROR: " + e.getMessage());
        }
    }

    private void handleResumeTask(String traceId, ResumeTaskCommand cmd) {
        logger.info("ResumeTask not implemented for: " + cmd.getTargetFunction());
        sendCompleted(traceId, "RESUME_NOT_IMPLEMENTED");
    }

    protected void sendCompleted(String traceId, String result) {
        if (!running || requestObserver == null) return;
        
        WorkerMessage msg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setCompleted(TaskCompleted.newBuilder()
                        .setTraceId(traceId)
                        .setResult(result)
                        .build())
                .build();
        requestObserver.onNext(msg);
        logger.info("Sent completed message, trace_id: " + traceId);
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

    public static class TaskResult {
        private final boolean completed;
        private final String result;
        private final String currentFunction;
        private final String yieldReason;

        private TaskResult(boolean completed, String result, String currentFunction, String yieldReason) {
            this.completed = completed;
            this.result = result;
            this.currentFunction = currentFunction;
            this.yieldReason = yieldReason;
        }

        public static TaskResult completed(String result) {
            return new TaskResult(true, result, null, null);
        }

        public static TaskResult yielded(String currentFunction, String yieldReason) {
            return new TaskResult(false, null, currentFunction, yieldReason);
        }

        public boolean isCompleted() {
            return completed;
        }

        public boolean isYielded() {
            return !completed;
        }

        public String getResult() {
            return result;
        }

        public String getCurrentFunction() {
            return currentFunction;
        }

        public String getYieldReason() {
            return yieldReason;
        }
    }
}