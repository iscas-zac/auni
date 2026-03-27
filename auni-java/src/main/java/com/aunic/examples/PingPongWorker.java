package com.aunic.examples;

import com.aunic.worker.AunicWorker;

public class PingPongWorker extends AunicWorker {

    public PingPongWorker(String workerId, int port, String logDir) {
        super(workerId, port, logDir);
    }

    @Override
    protected String getEngineVersion() {
        return "1.0.0";
    }

    @Override
    protected int getMaxConcurrentTasks() {
        return 1;
    }

    @Override
    protected TaskResult handleTask(String traceId, String functionSignature, String projectPath) {
        logger.info("Handling task: " + functionSignature);
        
        if ("ping".equals(functionSignature)) {
            String result = "pong from Java worker";
            logger.info("Ping received, sending pong");
            return TaskResult.completed(result);
        }
        
        logger.warn("Unknown function: " + functionSignature);
        return TaskResult.completed("UNKNOWN_FUNCTION: " + functionSignature);
    }

    public static void main(String[] args) throws Exception {
        WorkerConfig config = WorkerConfig.fromArgs(args, "pingpong-java");

        PingPongWorker worker = new PingPongWorker(config.workerId, config.port, config.logDir);
        
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            worker.shutdown();
        }));

        worker.start();
    }
}