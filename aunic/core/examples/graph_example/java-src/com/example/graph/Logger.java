package com.example.graph;

public class Logger {
    private LogLevel level;
    
    public Logger() {
        this.level = LogLevel.INFO;
    }
    
    public void setLevel(LogLevel level) {
        this.level = level;
    }
    
    public void log(String message) {
        printLog(LogLevel.INFO, message);
    }
    
    public void debug(String message) {
        printLog(LogLevel.DEBUG, message);
    }
    
    public void warn(String message) {
        printLog(LogLevel.WARN, message);
    }
    
    public void error(String message) {
        printLog(LogLevel.ERROR, message);
    }
    
    private void printLog(LogLevel level, String message) {
        System.out.println("[" + level + "] " + message);
    }
    
    public enum LogLevel {
        DEBUG,
        INFO,
        WARN,
        ERROR
    }
}
