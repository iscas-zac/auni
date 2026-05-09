package com.aunic.worker;

import com.aunic.TaskCompleted;
import java.util.Map;

public interface TaskHandler {
    TaskCompleted.Builder handle(String traceId, String interactionType, Map<String, String> parameters, TaskContext context);

    default boolean canHandle(String interactionType) {
        return true;
    }
}
