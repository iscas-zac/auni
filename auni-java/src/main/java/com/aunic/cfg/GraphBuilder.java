package com.aunic.cfg;

import com.aunic.cfg.ir.Graph;
import com.aunic.cfg.ir.GraphNode;
import com.github.javaparser.*;
import com.github.javaparser.ast.*;
import com.github.javaparser.ast.body.*;
import com.github.javaparser.ast.expr.*;
import com.github.javaparser.ast.stmt.*;

import java.util.*;

public class GraphBuilder {

    private Graph graph;
    private Map<String, Long> funcSignatureToId;
    private Map<String, Long> firstIdentifierIds;
    private Stack<String> currentFunctionSig;
    private String currentSourceFile;

    public GraphBuilder() {
        this.graph = new Graph();
        this.funcSignatureToId = new HashMap<>();
        this.firstIdentifierIds = new HashMap<>();
        this.currentFunctionSig = new Stack<>();
    }

    public Graph build(CompilationUnit cu, String sourceFile) {
        this.currentSourceFile = sourceFile;
        visitCompilationUnit(cu);
        return graph;
    }

    public Graph buildFromString(String sourceCode, String sourceFile) {
        JavaParser parser = new JavaParser();
        CompilationUnit cu = parser.parse(sourceCode).getResult()
                .orElseThrow(() -> new RuntimeException("Failed to parse source code"));
        return build(cu, sourceFile);
    }

    private void visitCompilationUnit(CompilationUnit cu) {
        for (TypeDeclaration<?> typeDecl : cu.getTypes()) {
            if (typeDecl instanceof ClassOrInterfaceDeclaration) {
                visitClassOrInterface((ClassOrInterfaceDeclaration) typeDecl);
            }
        }
    }

    private void visitClassOrInterface(ClassOrInterfaceDeclaration cls) {
        String className = cls.getNameAsString();
        String packagePrefix = "";
        if (cls.getParentNode().isPresent()) {
            Node parent = cls.getParentNode().get();
            while (parent != null) {
                if (parent instanceof CompilationUnit) {
                    CompilationUnit cu = (CompilationUnit) parent;
                    packagePrefix = cu.getPackageDeclaration()
                            .map(pd -> pd.getNameAsString() + ".")
                            .orElse("");
                    break;
                }
                parent = parent.getParentNode().orElse(null);
            }
        }
        String fullClassName = packagePrefix + className;

        Map<String, String> methodSigs = new LinkedHashMap<>();
        for (MethodDeclaration m : cls.findAll(MethodDeclaration.class)) {
            StringBuilder p = new StringBuilder();
            for (int i = 0; i < m.getParameters().size(); i++) {
                if (i > 0) p.append(",");
                p.append(m.getParameters().get(i).getType().asString());
            }
            String sig = fullClassName + "." + m.getNameAsString() + "(" + p + "):" + m.getType().asString();
            methodSigs.put(m.getNameAsString(), sig);
        }

        for (MethodDeclaration method : cls.findAll(MethodDeclaration.class)) {
            visitMethodDeclaration(method, className, fullClassName, methodSigs);
        }
    }

    private void visitMethodDeclaration(MethodDeclaration method, String className, String fullClassName,
                                        Map<String, String> methodSigs) {
        String methodName = method.getNameAsString();
        String signature = methodSigs.get(methodName);
        
        GraphNode funcNode = createNodeFromAst("function", methodName, method);
        graph.putFuncSignatureId(signature, funcNode.getId());
        funcSignatureToId.put(signature, funcNode.getId());

        funcNode.putAttribute("signature", signature)
                .putAttribute("return_type", method.getType().asString())
                .putAttribute("class", className)
                .putAttribute("accuracy", "accurate");

        if (method.isNative()) {
            funcNode.putAttribute("is_native", "true");
        }

        currentFunctionSig.push(signature);

        Map<String, Long> varIds = new HashMap<>();

        for (Parameter param : method.getParameters()) {
            GraphNode paramNode = createNodeFromAst("parameter", param.getNameAsString(), param);
            varIds.put(param.getNameAsString(), paramNode.getId());
            paramNode.putAttribute("function", signature)
                    .putAttribute("type", param.getType().asString())
                    .putAttribute("accuracy", "accurate");
            graph.addEdge(funcNode.getId(), paramNode.getId(), "parameter_to", "accurate");
        }

        if (method.getBody().isPresent()) {
            visitBlockStmt(method.getBody().get(), varIds);
        }

        currentFunctionSig.pop();
    }

    private void visitBlockStmt(BlockStmt block, Map<String, Long> varIds) {
        for (Statement stmt : block.getStatements()) {
            visitStatement(stmt, varIds);
        }
    }

    private void visitStatement(Statement stmt, Map<String, Long> varIds) {
        if (stmt.isExpressionStmt()) {
            visitExpressionStmt(stmt.asExpressionStmt(), varIds);
        } else if (stmt.isReturnStmt()) {
            visitReturnStmt(stmt.asReturnStmt(), varIds);
        } else if (stmt.isIfStmt()) {
            visitIfStmt(stmt.asIfStmt(), varIds);
        } else if (stmt.isForStmt()) {
            visitForStmt(stmt.asForStmt(), varIds);
        } else if (stmt.isWhileStmt()) {
            visitWhileStmt(stmt.asWhileStmt(), varIds);
        } else if (stmt.isDoStmt()) {
            visitDoStmt(stmt.asDoStmt(), varIds);
        } else if (stmt.isForEachStmt()) {
            visitForEachStmt(stmt.asForEachStmt(), varIds);
        } else if (stmt.isBlockStmt()) {
            visitBlockStmt(stmt.asBlockStmt(), varIds);
        } else if (stmt.isSwitchStmt()) {
            visitSwitchStmt(stmt.asSwitchStmt(), varIds);
        }
    }

    private void visitExpressionStmt(ExpressionStmt stmt, Map<String, Long> varIds) {
        Expression expr = stmt.getExpression();
        if (expr.isMethodCallExpr()) {
            visitMethodCallExpr(expr.asMethodCallExpr(), varIds);
        } else if (expr.isAssignExpr()) {
            visitAssignExpr(expr.asAssignExpr(), varIds);
        } else if (expr.isVariableDeclarationExpr()) {
            visitVariableDeclarationExpr(expr.asVariableDeclarationExpr(), varIds);
        } else {
            visitExpression(expr, varIds);
        }
    }

    private void visitVariableDeclarationExpr(VariableDeclarationExpr decl, Map<String, Long> varIds) {
        String type = decl.getElementType().asString();
        
        for (VariableDeclarator var : decl.getVariables()) {
            String varName = var.getNameAsString();
            SimpleName varNameNode = var.getName();
            
            GraphNode varNode = createNodeFromAst("variable", varName, varNameNode);
            varIds.put(varName, varNode.getId());
            varNode.putAttribute("type", type)
                    .putAttribute("function", currentFunctionSig.peek())
                    .putAttribute("accuracy", "accurate");

            GraphNode identifierNode = createNodeFromAst("identifier", varName, varNameNode);
            graph.addEdge(identifierNode.getId(), varNode.getId(), "ref", "accurate");
            updateFirstIdentifier(varName, identifierNode.getId());

            GraphNode instrNode = createNodeFromAst("instruction", "assign", var);
            graph.addEdge(instrNode.getId(), identifierNode.getId(), "assign_to", "accurate");
            instrNode.putAttribute("kind", "assign")
                    .putAttribute("assigned_var", varName);

            if (var.getInitializer().isPresent()) {
                Expression init = var.getInitializer().get();
                visitExpression(init, varIds);
            }
        }
    }

    private void visitAssignExpr(AssignExpr assign, Map<String, Long> varIds) {
        GraphNode instrNode = createNodeFromAst("instruction", "assign", assign);
        instrNode.putAttribute("kind", "assign");

        if (assign.getTarget().isNameExpr()) {
            NameExpr target = assign.getTarget().asNameExpr();
            String varName = target.getNameAsString();
            GraphNode nameNode = createNodeFromAst("identifier", varName, target.getName());
            
            if (varIds.containsKey(varName)) {
                graph.addEdge(nameNode.getId(), varIds.get(varName), "ref", "accurate");
                updateFirstIdentifier(varName, nameNode.getId());
            }
            graph.addEdge(instrNode.getId(), nameNode.getId(), "assign_to", "accurate");
            instrNode.putAttribute("assigned_var", varName);
        }

        visitExpression(assign.getValue(), varIds);
    }

    private List<GraphNode> visitMethodCallExpr(MethodCallExpr call, Map<String, Long> varIds) {
        List<GraphNode> identifiers = new ArrayList<>();
        String target = call.getNameAsString();
        
        GraphNode callNode = createNodeFromAst("instruction", "call", call);
        callNode.putAttribute("kind", "call")
                .putAttribute("call_target", target);

        String fullTarget = resolveCallTarget(target, call.getArguments().size());
        GraphNode targetFuncNode = graph.getOrCreateFunctionNode(fullTarget, fullTarget);
        graph.addEdge(callNode.getId(), targetFuncNode.getId(), "calls", "may");

        for (int i = 0; i < call.getArguments().size(); i++) {
            Expression arg = call.getArguments().get(i);
            List<GraphNode> argIdentifiers = visitExpression(arg, varIds);
            identifiers.addAll(argIdentifiers);

            if (!argIdentifiers.isEmpty()) {
                for (GraphNode argNode : argIdentifiers) {
                    String argVar = argNode.getName();
                    graph.addEdge(argNode.getId(), targetFuncNode.getId(), "argument_to", "may")
                            .putAttribute("arg_index", String.valueOf(i))
                            .putAttribute("arg_name", argVar);
                }
            } else {
                String literalValue = arg.toString();
                GraphNode literalNode = createNodeFromAst("literal", literalValue, arg);
                graph.addEdge(literalNode.getId(), targetFuncNode.getId(), "argument_to", "may")
                        .putAttribute("arg_index", String.valueOf(i))
                        .putAttribute("arg_value", literalValue);
            }
        }
        
        return identifiers;
    }

    private void visitReturnStmt(ReturnStmt stmt, Map<String, Long> varIds) {
        GraphNode returnNode = createNodeFromAst("instruction", "return", stmt);
        returnNode.putAttribute("kind", "return");

        if (stmt.getExpression().isPresent()) {
            visitExpression(stmt.getExpression().get(), varIds);
        }

        String currentSig = currentFunctionSig.peek();
        if (funcSignatureToId.containsKey(currentSig)) {
            graph.addEdge(funcSignatureToId.get(currentSig), returnNode.getId(), "return_to", "accurate");
        }
    }

    private void visitIfStmt(IfStmt ifStmt, Map<String, Long> varIds) {
        GraphNode condNode = createNodeFromAst("instruction", "condition", ifStmt);
        condNode.putAttribute("kind", "condition")
                .putAttribute("text", ifStmt.getCondition().toString().trim());

        visitExpression(ifStmt.getCondition(), varIds);

        visitStatement(ifStmt.getThenStmt(), varIds);

        if (ifStmt.getElseStmt().isPresent()) {
            visitStatement(ifStmt.getElseStmt().get(), varIds);
        }
    }

    private void visitForStmt(ForStmt forStmt, Map<String, Long> varIds) {
        for (Expression init : forStmt.getInitialization()) {
            if (init.isVariableDeclarationExpr()) {
                visitVariableDeclarationExpr(init.asVariableDeclarationExpr(), varIds);
            } else if (init.isAssignExpr()) {
                visitAssignExpr(init.asAssignExpr(), varIds);
            }
        }

        if (forStmt.getCompare().isPresent()) {
            visitExpression(forStmt.getCompare().get(), varIds);
        }

        visitStatement(forStmt.getBody(), varIds);

        for (Expression update : forStmt.getUpdate()) {
            visitExpression(update, varIds);
        }
    }

    private void visitWhileStmt(WhileStmt whileStmt, Map<String, Long> varIds) {
        visitExpression(whileStmt.getCondition(), varIds);
        visitStatement(whileStmt.getBody(), varIds);
    }

    private void visitDoStmt(DoStmt doStmt, Map<String, Long> varIds) {
        visitStatement(doStmt.getBody(), varIds);
        visitExpression(doStmt.getCondition(), varIds);
    }

    private void visitForEachStmt(ForEachStmt foreachStmt, Map<String, Long> varIds) {
        VariableDeclarationExpr varDecl = foreachStmt.getVariable();
        for (VariableDeclarator var : varDecl.getVariables()) {
            String varName = var.getNameAsString();
            GraphNode varNode = createNodeFromAst("variable", varName, var.getName());
            varIds.put(varName, varNode.getId());
        }

        visitStatement(foreachStmt.getBody(), varIds);
    }

    private void visitSwitchStmt(SwitchStmt switchStmt, Map<String, Long> varIds) {
        visitExpression(switchStmt.getSelector(), varIds);
        for (SwitchEntry entry : switchStmt.getEntries()) {
            for (Statement stmt : entry.getStatements()) {
                visitStatement(stmt, varIds);
            }
        }
    }

    private List<GraphNode> visitExpression(Expression expr, Map<String, Long> varIds) {
        List<GraphNode> identifiers = new ArrayList<>();
        
        if (expr.isNameExpr()) {
            NameExpr nameExpr = expr.asNameExpr();
            String varName = nameExpr.getNameAsString();
            GraphNode identifierNode = createNodeFromAst("identifier", varName, nameExpr.getName());
            identifiers.add(identifierNode);
            
            if (varIds.containsKey(varName)) {
                graph.addEdge(identifierNode.getId(), varIds.get(varName), "ref", "accurate");
                String key = currentFunctionSig.peek() + ":" + varName;
                Long firstId = firstIdentifierIds.get(key);
                if (firstId != null && !firstId.equals(identifierNode.getId())) {
                    graph.addEdge(identifierNode.getId(), firstId, "dataflow", "accurate");
                }
            }
        } else if (expr.isMethodCallExpr()) {
            identifiers.addAll(visitMethodCallExpr(expr.asMethodCallExpr(), varIds));
        } else if (expr.isObjectCreationExpr()) {
            ObjectCreationExpr oce = expr.asObjectCreationExpr();
            GraphNode newNode = createNodeFromAst("instruction", "new", oce);
            newNode.putAttribute("kind", "new")
                    .putAttribute("new_type", oce.getTypeAsString());

            GraphNode heapNode = createNodeFromAst("heap_object", "", oce);
            heapNode.putAttribute("type", oce.getTypeAsString())
                    .putAttribute("function", currentFunctionSig.peek())
                    .putAttribute("accuracy", "accurate");
            graph.addEdge(newNode.getId(), heapNode.getId(), "points_to", "accurate");

            for (Expression arg : oce.getArguments()) {
                identifiers.addAll(visitExpression(arg, varIds));
            }
        } else if (expr.isAssignExpr()) {
            visitAssignExpr(expr.asAssignExpr(), varIds);
        } else if (expr.isVariableDeclarationExpr()) {
            visitVariableDeclarationExpr(expr.asVariableDeclarationExpr(), varIds);
        } else {
            for (Node child : expr.getChildNodes()) {
                if (child instanceof Expression) {
                    identifiers.addAll(visitExpression((Expression) child, varIds));
                }
            }
        }
        
        return identifiers;
    }

    private GraphNode createNodeFromAst(String nodeType, String name, Node astNode) {
        GraphNode node = graph.addNode(nodeType, name);
        node.putAttribute("ast_node_type", astNode.getClass().getSimpleName());
        
        if (astNode.getRange().isPresent()) {
            var range = astNode.getRange().get();
            
            node.setSourceFile(currentSourceFile)
                    .setStartLine(range.begin.line - 1)
                    .setStartColumn(range.begin.column - 1)
                    .setEndLine(range.end.line - 1)
                    .setEndColumn(range.end.column);
        } else {
            node.putAttribute("no_range", "true");
        }
        
        return node;
    }

    private void updateFirstIdentifier(String varName, Long id) {
        String key = currentFunctionSig.peek() + ":" + varName;
        if (!firstIdentifierIds.containsKey(key)) {
            firstIdentifierIds.put(key, id);
        }
    }

    private String resolveCallTarget(String name, int argCount) {
        if (currentFunctionSig.isEmpty()) {
            return name;
        }
        String currentSig = currentFunctionSig.peek();
        int dotIdx = currentSig.lastIndexOf('.');
        String classPrefix = currentSig.substring(0, dotIdx + 1);
        return classPrefix + name + "(" + createArgPlaceholder(argCount) + "):?";
    }

    private String createArgPlaceholder(int count) {
        if (count == 0) return "";
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < count; i++) {
            if (i > 0) sb.append(",");
            sb.append("?");
        }
        return sb.toString();
    }
}