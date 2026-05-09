package com.aunic.examples;

import com.aunic.TaskCompleted;
import com.aunic.worker.AunicWorker;
import com.aunic.worker.TaskHandler;
import com.aunic.worker.TaskContext;

import java.util.Map;

public class PingPongWorker {

    public static void main(String[] args) throws Exception {
        AunicWorker.WorkerConfig config = AunicWorker.WorkerConfig.fromArgs(args, "pingpong-java");

        AunicWorker worker = new AunicWorker(config.workerId, config.port, config.logDir)
            .addHandler(new PingHandler())
            .addHandler(new EchoHandler());

        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            worker.shutdown();
        }));

        worker.start();
    }

    static class PingHandler implements TaskHandler {
        @Override
        public boolean canHandle(String interactionType) {
            return "ping".equals(interactionType);
        }

        @Override
        public TaskCompleted.Builder handle(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
            context.logInfo("Ping received, sending pong");
            return TaskCompleted.newBuilder()
                    .setSuccess(true)
                    .setSimpleText("pong from Java worker");
        }
    }

    static class EchoHandler implements TaskHandler {
        @Override
        public boolean canHandle(String interactionType) {
            return interactionType.startsWith("echo");
        }

        @Override
        public TaskCompleted.Builder handle(String traceId, String interactionType, Map<String, String> parameters, TaskContext context) {
            String message = parameters.getOrDefault("message", interactionType);
            context.logInfo("Echo: " + message);
            return TaskCompleted.newBuilder()
                    .setSuccess(true)
                    .setSimpleText("echo: " + message);
        }
    }
}
