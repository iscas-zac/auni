package com.aunic.cfg;

import com.github.javaparser.ast.body.MethodDeclaration;
import com.github.javaparser.ast.body.ClassOrInterfaceDeclaration;
import com.github.javaparser.ast.expr.MethodCallExpr;
import java.util.List;

public class CfgUtils {

    public static boolean isSimpleIdentifier(String s) {
        if (s == null || s.isEmpty()) return false;
        if (!Character.isJavaIdentifierStart(s.charAt(0))) return false;
        for (int i = 1; i < s.length(); i++) {
            if (!Character.isJavaIdentifierPart(s.charAt(i))) return false;
        }
        return true;
    }

    public static String resolveCallTarget(String callName, int argCount, CfgDataStructures.FunctionCfgInfo info) {
        if (info.localMethodSigs.containsKey(callName)) {
            return info.localMethodSigs.get(callName);
        }
        StringBuilder sb = new StringBuilder();
        sb.append(callName).append("(");
        for (int i = 0; i < argCount; i++) {
            if (i > 0) sb.append(",");
            sb.append("?");
        }
        sb.append(")");
        return sb.toString();
    }

    public static void extractMethodCalls(MethodDeclaration method, List<String> calls, String fullClassName, ClassOrInterfaceDeclaration cls) {
        java.util.Map<String, String> localMethods = new java.util.LinkedHashMap<>();
        cls.findAll(MethodDeclaration.class).forEach(m -> {
            StringBuilder params = new StringBuilder();
            for (int i = 0; i < m.getParameters().size(); i++) {
                if (i > 0) params.append(",");
                params.append(m.getParameters().get(i).getType().asString());
            }
            String sig = fullClassName + "." + m.getNameAsString() + "(" + params + "):" + m.getType().asString();
            localMethods.put(m.getNameAsString(), sig);
        });

        method.findAll(MethodCallExpr.class).forEach(call -> {
            String callName = call.getNameAsString();
            if (localMethods.containsKey(callName)) {
                calls.add(localMethods.get(callName));
            } else {
                StringBuilder sb = new StringBuilder();
                sb.append(callName).append("(");
                for (int i = 0; i < call.getArguments().size(); i++) {
                    if (i > 0) sb.append(",");
                    sb.append("?");
                }
                sb.append(")");
                calls.add(sb.toString());
            }
        });
    }

    public static void extractAnnotations(MethodDeclaration method, CfgDataStructures.FunctionCfgInfo info) {
        method.getAnnotations().forEach(annotation -> {
            CfgDataStructures.AnnotationInfo annInfo = new CfgDataStructures.AnnotationInfo(annotation.getNameAsString());
            annotation.findAll(com.github.javaparser.ast.expr.MemberValuePair.class).forEach(pair -> {
                String key = pair.getNameAsString();
                String value = pair.getValue().toString();
                annInfo.attributes.put(key, value);
            });
            info.annotations.add(annInfo);
        });
    }
}
