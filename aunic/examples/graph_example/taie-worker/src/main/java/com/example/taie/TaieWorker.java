package com.example.taie;

import com.aunic.worker.AunicWorker;
import com.aunic.worker.TaskHandler;
import com.aunic.worker.TaskContext;

import pascal.taie.Main;
import pascal.taie.World;
import pascal.taie.ir.IR;
import pascal.taie.ir.exp.InvokeDynamic;
import pascal.taie.ir.exp.InvokeExp;
import pascal.taie.ir.stmt.Invoke;
import pascal.taie.language.classes.JClass;
import pascal.taie.language.classes.JMethod;

import java.io.File;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public class TaieWorker {

    private static final boolean DEBUG = Boolean.getBoolean("taie.worker.debug");
    private static final String JAVA_HOME = System.getProperty("java.home");
    private static final ExecutorService analysisExecutor = Executors.newCachedThreadPool();

    private static void debug(String msg) {
        if (DEBUG) {
            System.err.println("[DEBUG] " + msg);
            System.err.flush();
        }
    }

    public static void main(String[] args) throws Exception {
        debug("TaieWorker starting with args: " + String.join(", ", args));
        
        AunicWorker.WorkerConfig config = AunicWorker.WorkerConfig.fromArgs(args, "taie-worker");

        AunicWorker worker = new AunicWorker(config.workerId, config.port, config.logDir)
            .addHandler(new AnalyzeJarHandler())
            .addHandler(new BuildCallGraphHandler())
            .addHandler(new ListMethodsHandler())
            .addHandler(new GetCallersHandler())
            .addHandler(new GetCalleesHandler());
        
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            debug("Shutdown hook triggered");
            worker.shutdown();
            analysisExecutor.shutdown();
        }));

        worker.start();
    }
    
    static class AnalyzeJarHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return functionSignature.startsWith("analyzeJar:");
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            String jarPath = functionSignature.substring("analyzeJar:".length());
            context.logInfo("Analyzing JAR: " + jarPath);
            
            File jarFile = new File(jarPath);
            if (!jarFile.exists()) {
                return "ERROR: JAR file not found: " + jarPath;
            }
            
            try {
                return runTaieAnalysis(jarPath, context);
            } catch (Exception e) {
                context.logError("Analysis failed: " + e.getMessage());
                return "ERROR: " + e.getMessage();
            }
        }
    }
    
    static class BuildCallGraphHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return "buildCallGraph".equals(functionSignature);
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            context.logInfo("Building call graph...");
            
            try {
                World world = World.get();
                if (world == null) {
                    return "ERROR: No analysis result. Run analyzeJar first.";
                }
                
                StringBuilder result = new StringBuilder();
                result.append("CALL_GRAPH_START\n");
                
                for (JClass jClass : world.getClassHierarchy().applicationClasses().toList()) {
                    for (JMethod method : jClass.getDeclaredMethods()) {
                        String methodSig = method.toString();
                        IR ir = method.getIR();
                        if (ir != null) {
                            for (Invoke invoke : ir.invokes(true).toList()) {
                                InvokeExp invokeExp = invoke.getInvokeExp();
                                if (invokeExp instanceof InvokeDynamic) {
                                    continue;
                                }
                                try {
                                    JMethod callee = invokeExp.getMethodRef().resolve();
                                    if (callee != null) {
                                        result.append(methodSig).append(" -> ").append(callee.toString()).append("\n");
                                    }
                                } catch (Exception e) {
                                    debug("Failed to resolve callee in " + methodSig + ": " + e.getMessage());
                                }
                            }
                        }
                    }
                }
                
                result.append("CALL_GRAPH_END\n");
                return result.toString();
            } catch (Exception e) {
                context.logError("Build call graph failed: " + e.getMessage());
                return "ERROR: " + e.getMessage();
            }
        }
    }
    
    static class ListMethodsHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return "listMethods".equals(functionSignature);
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            context.logInfo("Listing methods...");
            
            try {
                World world = World.get();
                if (world == null) {
                    return "ERROR: No analysis result. Run analyzeJar first.";
                }
                
                StringBuilder result = new StringBuilder();
                result.append("METHODS_START\n");
                
                for (JClass jClass : world.getClassHierarchy().applicationClasses().toList()) {
                    for (JMethod method : jClass.getDeclaredMethods()) {
                        result.append(method.toString()).append("\n");
                    }
                }
                
                result.append("METHODS_END\n");
                return result.toString();
            } catch (Exception e) {
                context.logError("List methods failed: " + e.getMessage());
                return "ERROR: " + e.getMessage();
            }
        }
    }
    
    static class GetCallersHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return functionSignature.startsWith("getCallers:");
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            String targetMethod = functionSignature.substring("getCallers:".length());
            context.logInfo("Getting callers for: " + targetMethod);
            
            try {
                World world = World.get();
                if (world == null) {
                    return "ERROR: No analysis result. Run analyzeJar first.";
                }
                
                StringBuilder result = new StringBuilder();
                result.append("CALLERS_START\n");
                
                for (JClass jClass : world.getClassHierarchy().applicationClasses().toList()) {
                    for (JMethod method : jClass.getDeclaredMethods()) {
                        IR ir = method.getIR();
                        if (ir != null) {
                            for (Invoke invoke : ir.invokes(true).toList()) {
                                InvokeExp invokeExp = invoke.getInvokeExp();
                                if (invokeExp instanceof InvokeDynamic) {
                                    continue;
                                }
                                try {
                                    JMethod callee = invokeExp.getMethodRef().resolve();
                                    if (callee != null && callee.toString().contains(targetMethod)) {
                                        result.append(method.toString()).append("\n");
                                    }
                                } catch (Exception e) {
                                    debug("Failed to resolve callee: " + e.getMessage());
                                }
                            }
                        }
                    }
                }
                
                result.append("CALLERS_END\n");
                return result.toString();
            } catch (Exception e) {
                context.logError("Get callers failed: " + e.getMessage());
                return "ERROR: " + e.getMessage();
            }
        }
    }
    
    static class GetCalleesHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return functionSignature.startsWith("getCallees:");
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            String targetMethod = functionSignature.substring("getCallees:".length());
            context.logInfo("Getting callees for: " + targetMethod);
            
            try {
                World world = World.get();
                if (world == null) {
                    return "ERROR: No analysis result. Run analyzeJar first.";
                }
                
                StringBuilder result = new StringBuilder();
                result.append("CALLEES_START\n");
                
                for (JClass jClass : world.getClassHierarchy().applicationClasses().toList()) {
                    for (JMethod method : jClass.getDeclaredMethods()) {
                        if (method.toString().contains(targetMethod)) {
                            IR ir = method.getIR();
                            if (ir != null) {
                                for (Invoke invoke : ir.invokes(true).toList()) {
                                    InvokeExp invokeExp = invoke.getInvokeExp();
                                    if (invokeExp instanceof InvokeDynamic) {
                                        continue;
                                    }
                                    try {
                                        JMethod callee = invokeExp.getMethodRef().resolve();
                                        if (callee != null) {
                                            result.append(callee.toString()).append("\n");
                                        }
                                    } catch (Exception e) {
                                        debug("Failed to resolve callee: " + e.getMessage());
                                    }
                                }
                            }
                        }
                    }
                }
                
                result.append("CALLEES_END\n");
                return result.toString();
            } catch (Exception e) {
                context.logError("Get callees failed: " + e.getMessage());
                return "ERROR: " + e.getMessage();
            }
        }
    }
    
    private static String runTaieAnalysis(String jarPath, TaskContext context) {
        String[] taieArgs = {
            "-acp", jarPath,
            "-pp",
            "-ap",
            "-m", "com.example.graph.Main",
            "--pre-build-ir"
        };
        
        context.logInfo("Running Tai-e with args: " + String.join(" ", taieArgs));
        debug("Calling Main.buildWorld() with args: " + String.join(" ", taieArgs));
        
        try {
            CompletableFuture<String> future = CompletableFuture.supplyAsync(() -> {
                try {
                    Main.buildWorld(taieArgs);
                    return "OK";
                } catch (Exception e) {
                    debug("Main.buildWorld() failed: " + e.getMessage());
                    return "ERROR: " + e.getMessage();
                }
            }, analysisExecutor);
            
            String buildResult = future.join();
            
            if (buildResult.startsWith("ERROR")) {
                return buildResult;
            }
            
            context.logInfo("Tai-e analysis completed");
            
            World world = World.get();
            if (world != null) {
                int classCount = world.getClassHierarchy().applicationClasses().toList().size();
                context.logInfo("Loaded " + classCount + " application classes");
                return "SUCCESS: Analyzed " + jarPath + ", loaded " + classCount + " classes";
            } else {
                return "WARNING: Analysis completed but World is null";
            }
        } catch (Exception e) {
            context.logError("Tai-e failed: " + e.getMessage());
            return "ERROR: " + e.getMessage();
        }
    }
}
