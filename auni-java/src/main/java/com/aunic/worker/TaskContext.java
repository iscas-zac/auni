package com.aunic.worker;

public class TaskContext {
    private final AunicWorker worker;
    private final String workerId;
    private final String traceId;
    private final WorkerLogger logger;

    public TaskContext(AunicWorker worker, String traceId, WorkerLogger logger) {
        this.worker = worker;
        this.workerId = worker.workerId;
        this.traceId = traceId;
        this.logger = logger;
    }

    public AunicWorker getWorker() {
        return worker;
    }

    public String getWorkerId() {
        return workerId;
    }

    public String getTraceId() {
        return traceId;
    }

    public WorkerLogger getLogger() {
        return logger;
    }

    public void logInfo(String message) {
        logger.info(message);
    }

    public void logError(String message) {
        logger.error(message);
    }

    public void logError(String message, Throwable t) {
        logger.error(message, t);
    }
}
