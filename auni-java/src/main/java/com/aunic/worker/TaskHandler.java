package com.aunic.worker;

public interface TaskHandler {
    String handle(String traceId, String functionSignature, String projectPath, TaskContext context);
    
    default boolean canHandle(String functionSignature) {
        return true;
    }
}
