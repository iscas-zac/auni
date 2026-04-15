package com.aunic.examples;

import com.aunic.worker.AunicWorker;
import com.aunic.worker.TaskHandler;
import com.aunic.worker.TaskContext;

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
        public boolean canHandle(String functionSignature) {
            return "ping".equals(functionSignature);
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            context.logInfo("Ping received, sending pong");
            return "pong from Java worker";
        }
    }
    
    static class EchoHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return functionSignature.startsWith("echo:");
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            String message = functionSignature.substring(5);
            context.logInfo("Echo: " + message);
            return "echo: " + message;
        }
    }
}
