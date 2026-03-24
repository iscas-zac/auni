package com.aunic.grpc;

import io.grpc.ManagedChannel;
import io.grpc.ManagedChannelBuilder;
import io.grpc.stub.StreamObserver;

import com.aunic.WorkerMessage;
import com.aunic.OrchestrationMessage;
import com.aunic.WorkerReady;
import com.aunic.TaskCompleted;
import com.aunic.WorkerLog;
import com.aunic.StartTaskCommand;
import com.aunic.ResumeTaskCommand;
import com.aunic.ShutdownCommand;
import com.aunic.AnalysisOrchestratorGrpc;

import java.util.concurrent.CountDownLatch;

public class PingPongWorker {
    private final ManagedChannel channel;
    private final AnalysisOrchestratorGrpc.AnalysisOrchestratorStub stub;
    private final String workerId;
    private StreamObserver<WorkerMessage> requestObserver;

    public PingPongWorker(String host, int port, String workerId) {
        this.workerId = workerId;
        this.channel = ManagedChannelBuilder.forAddress(host, port)
                .usePlaintext()
                .build();
        this.stub = AnalysisOrchestratorGrpc.newStub(channel);
    }

    public void start() throws InterruptedException {
        CountDownLatch finishLatch = new CountDownLatch(1);

        StreamObserver<OrchestrationMessage> responseObserver = new StreamObserver<OrchestrationMessage>() {
            @Override
            public void onNext(OrchestrationMessage message) {
                System.out.println("[AUNIC] Received orchestration message with trace_id: " + message.getTraceId());
                
                if (message.hasStartTask()) {
                    StartTaskCommand cmd = message.getStartTask();
                    System.out.println("[AUNIC] StartTask: " + cmd.getFunctionSignature());
                    
                    handleTask(message.getTraceId(), cmd.getFunctionSignature());
                } else if (message.hasResumeTask()) {
                    ResumeTaskCommand cmd = message.getResumeTask();
                    System.out.println("[AUNIC] ResumeTask: " + cmd.getTargetFunction());
                } else if (message.hasShutdown()) {
                    ShutdownCommand cmd = message.getShutdown();
                    System.out.println("[AUNIC] Shutdown: " + cmd.getReason());
                    finishLatch.countDown();
                }
            }

            @Override
            public void onError(Throwable t) {
                System.err.println("[AUNIC] Error: " + t.getMessage());
                finishLatch.countDown();
            }

            @Override
            public void onCompleted() {
                System.out.println("[AUNIC] Server completed");
                finishLatch.countDown();
            }
        };

        requestObserver = stub.connectWorker(responseObserver);

        WorkerMessage readyMsg = WorkerMessage.newBuilder()
                .setWorkerId(workerId)
                .setReady(WorkerReady.newBuilder()
                        .setEngineVersion("1.0.0")
                        .setMaxConcurrrentTasks(1)
                        .build())
                .build();
        requestObserver.onNext(readyMsg);
        System.out.println("[AUNIC] Sent ready message");

        finishLatch.await();
    }

    private void handleTask(String traceId, String functionSignature) {
        if ("ping".equals(functionSignature)) {
            String result = "[AUNIC] pong from Java worker: " + workerId;
            
            WorkerMessage completedMsg = WorkerMessage.newBuilder()
                    .setWorkerId(workerId)
                    .setCompleted(TaskCompleted.newBuilder()
                            .setAnalyzedFunction(traceId + ":" + result)
                            .build())
                    .build();
            requestObserver.onNext(completedMsg);
            System.out.println("[AUNIC] Sent completed message with result: " + result);
        } else {
            WorkerMessage logMsg = WorkerMessage.newBuilder()
                    .setWorkerId(workerId)
                    .setLog(WorkerLog.newBuilder()
                            .setLevel(WorkerLog.LogLevel.INFO)
                            .setMessage("Unknown function: " + functionSignature)
                            .build())
                    .build();
            requestObserver.onNext(logMsg);
        }
    }

    public void shutdown() {
        if (requestObserver != null) {
            requestObserver.onCompleted();
        }
        if (channel != null) {
            channel.shutdown();
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 1) {
            System.err.println("Usage: PingPongWorker --port=<port>");
            System.exit(1);
        }

        int port = 50051;
        for (String arg : args) {
            if (arg.startsWith("--port=")) {
                port = Integer.parseInt(arg.substring("--port=".length()));
            }
        }
        String workerId = "pingpongtool";

        System.out.println("[AUNIC] Starting PingPongWorker on port " + port);

        PingPongWorker worker = new PingPongWorker("127.0.0.1", port, workerId);
        
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            System.out.println("[AUNIC] Shutting down...");
            worker.shutdown();
        }));

        worker.start();
    }
}
