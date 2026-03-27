package com.aunic.worker;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;
import java.util.concurrent.atomic.AtomicInteger;

public class WorkerLogger {
    private final String workerId;
    private final Path logDir;
    private final AtomicInteger fileIndex;
    private LocalDate currentDate;
    private Path currentLogFile;
    private static final DateTimeFormatter TIME_FORMATTER = DateTimeFormatter.ofPattern("HH:mm:ss.SSS");
    private static final DateTimeFormatter DATE_FORMATTER = DateTimeFormatter.ofPattern("yyyy-MM-dd");

    public WorkerLogger(String workerId, String logDirPath) {
        this.workerId = workerId;
        this.logDir = Paths.get(logDirPath);
        this.fileIndex = new AtomicInteger(0);
        this.currentDate = LocalDate.now();
        
        try {
            Files.createDirectories(logDir);
        } catch (IOException e) {
            System.err.println("Failed to create log directory: " + e.getMessage());
        }
        
        rotateLogFile();
    }

    private synchronized void rotateLogFile() {
        LocalDate today = LocalDate.now();
        if (!today.equals(currentDate) || currentLogFile == null) {
            currentDate = today;
            String dateStr = today.format(DATE_FORMATTER);
            int index = fileIndex.getAndIncrement();
            String fileName = String.format("%s-%03d.log", dateStr, index);
            currentLogFile = logDir.resolve(fileName);
        }
    }

    private void writeLog(String level, String message) {
        rotateLogFile();
        
        String timestamp = LocalDateTime.now().format(TIME_FORMATTER);
        String logLine = String.format("[%s] [%s] [%s] %s%n", timestamp, level, workerId, message);
        
        try {
            Files.write(currentLogFile, logLine.getBytes(), 
                java.nio.file.StandardOpenOption.CREATE, 
                java.nio.file.StandardOpenOption.APPEND);
        } catch (IOException e) {
            System.err.println("Failed to write log: " + e.getMessage());
        }
    }

    public void info(String message) {
        writeLog("INFO", message);
    }

    public void warn(String message) {
        writeLog("WARN", message);
    }

    public void error(String message) {
        writeLog("ERROR", message);
    }

    public void error(String message, Throwable t) {
        writeLog("ERROR", message + " - " + t.getMessage());
        for (StackTraceElement ste : t.getStackTrace()) {
            writeLog("ERROR", "    at " + ste.toString());
        }
    }

    public void debug(String message) {
        writeLog("DEBUG", message);
    }
}