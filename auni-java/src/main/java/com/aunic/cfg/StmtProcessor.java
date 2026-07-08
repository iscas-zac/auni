package com.aunic.cfg;

import com.github.javaparser.ast.expr.*;
import com.github.javaparser.ast.stmt.*;
import com.github.javaparser.ast.body.MethodDeclaration;
import java.util.ArrayList;
import java.util.List;

public class StmtProcessor {

    public static void buildCfg(MethodDeclaration method, CfgDataStructures.FunctionCfgInfo info) {
        CfgBuilder builder = new CfgBuilder(info.signature);
        builder.startBB("entry");
        info.entryBB = builder.currentBB().id;
        if (method.getBody().isPresent()) {
            processBlock(method.getBody().get(), builder, info);
        }
        info.blocks = builder.finish();
    }

    public static void processBlock(BlockStmt block, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        for (Statement stmt : block.getStatements()) {
            processStatement(stmt, builder, info);
        }
    }

    public static void processStatement(Statement stmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        if (stmt.isExpressionStmt()) {
            processExpressionStmt(stmt.asExpressionStmt(), builder, info);
        } else if (stmt.isReturnStmt()) {
            processReturnStmt(stmt.asReturnStmt(), builder, info);
        } else if (stmt.isIfStmt()) {
            processIfStmt(stmt.asIfStmt(), builder, info);
        } else if (stmt.isForStmt()) {
            processForStmt(stmt.asForStmt(), builder, info);
        } else if (stmt.isWhileStmt()) {
            processWhileStmt(stmt.asWhileStmt(), builder, info);
        } else if (stmt.isDoStmt()) {
            processDoStmt(stmt.asDoStmt(), builder, info);
        } else if (stmt.isForEachStmt()) {
            processForeachStmt(stmt.asForEachStmt(), builder, info);
        } else if (stmt.isBlockStmt()) {
            processBlock(stmt.asBlockStmt(), builder, info);
        } else if (stmt.isBreakStmt()) {
            builder.setTerminatorUnreachable();
            builder.startBB("after_break");
        } else if (stmt.isContinueStmt()) {
            builder.setTerminatorUnreachable();
            builder.startBB("after_continue");
        } else if (stmt.isTryStmt()) {
            processBlock(stmt.asTryStmt().getTryBlock(), builder, info);
        } else if (stmt.isSwitchStmt()) {
            processSwitchStmt(stmt.asSwitchStmt(), builder, info);
        } else if (stmt.isEmptyStmt()) {
        } else {
            String text = stmt.toString().trim();
            if (text.length() > 200) text = text.substring(0, 200);
            builder.addInstruction("other", text, stmt);
        }
    }

    public static void extractNestedCalls(Expression expr, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        expr.findAll(MethodCallExpr.class).forEach(call -> {
            String target = CfgUtils.resolveCallTarget(call.getNameAsString(), call.getArguments().size(), info);
            List<String> args = new ArrayList<>();
            for (int i = 0; i < call.getArguments().size(); i++) {
                args.add(call.getArguments().get(i).toString());
            }
            builder.addInstruction("call", target, call, "", target, args);
        });
        expr.findAll(ObjectCreationExpr.class).forEach(oce -> {
            String newType = oce.getTypeAsString();
            String newText = "new " + newType + "()";
            if (newText.length() > 200) newText = newText.substring(0, 200);
            long newId = builder.addNewInstruction(newText, oce, newType);
            String heapId = String.valueOf(newId);
            int heapLine = -1, heapCol = -1;
            if (oce.getRange().isPresent()) {
                heapLine = oce.getRange().get().begin.line - 1;
                heapCol = oce.getRange().get().begin.column - 1;
            }
            info.heapObjects.add(new String[]{heapId, newType,
                    String.valueOf(heapLine), String.valueOf(heapCol)});
        });
    }

    public static void processExpressionStmt(ExpressionStmt stmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        Expression expr = stmt.getExpression();
        if (expr.isMethodCallExpr()) {
            MethodCallExpr call = expr.asMethodCallExpr();
            call.getArguments().forEach(arg -> extractNestedCalls(arg, builder, info));
            String target = CfgUtils.resolveCallTarget(call.getNameAsString(), call.getArguments().size(), info);
            List<String> args = new ArrayList<>();
            for (int i = 0; i < call.getArguments().size(); i++) {
                args.add(call.getArguments().get(i).toString());
            }
            builder.addInstruction("call", target, call, "", target, args);
        } else if (expr.isAssignExpr()) {
            AssignExpr assign = expr.asAssignExpr();
            extractNestedCalls(assign.getValue(), builder, info);
            String text = stmt.toString().trim();
            if (text.length() > 200) text = text.substring(0, 200);
            String varName = "";
            if (assign.getTarget().isNameExpr()) {
                varName = assign.getTarget().asNameExpr().getNameAsString();
            }
            builder.addInstruction("assign", text, stmt, varName, "", new ArrayList<>());
        } else if (expr.isVariableDeclarationExpr()) {
            processVarDecl(expr.asVariableDeclarationExpr(), builder, info);
        } else {
            extractNestedCalls(expr, builder, info);
            String text = stmt.toString().trim();
            if (text.length() > 200) text = text.substring(0, 200);
            builder.addInstruction("other", text, stmt);
        }
    }

    public static void processVarDecl(VariableDeclarationExpr decl, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        decl.getVariables().forEach(var -> {
            CfgDataStructures.VarInfo varInfo = new CfgDataStructures.VarInfo();
            varInfo.name = var.getNameAsString();
            varInfo.type = var.getType().asString();
            if (var.getName().getRange().isPresent()) {
                var range = var.getName().getRange().get();
                varInfo.startLine = range.begin.line - 1;
                varInfo.startColumn = range.begin.column - 1;
                varInfo.endLine = range.end.line - 1;
                varInfo.endColumn = range.end.column;
            }

            long newInstrId = 0;
            if (var.getInitializer().isPresent()) {
                Expression init = var.getInitializer().get();
                if (init.isObjectCreationExpr()) {
                    ObjectCreationExpr oce = init.asObjectCreationExpr();
                    String newType = oce.getTypeAsString();
                    String newText = "new " + newType + "()";
                    if (newText.length() > 200) newText = newText.substring(0, 200);
                    newInstrId = builder.addNewInstruction(newText, oce, newType);
                    String heapId = String.valueOf(newInstrId);
                    int heapLine = -1, heapCol = -1;
                    if (oce.getRange().isPresent()) {
                        heapLine = oce.getRange().get().begin.line - 1;
                        heapCol = oce.getRange().get().begin.column - 1;
                    }
                    info.heapObjects.add(new String[]{heapId, newType,
                            String.valueOf(heapLine), String.valueOf(heapCol)});
                    for (Expression arg : oce.getArguments()) {
                        extractNestedCalls(arg, builder, info);
                    }
                } else {
                    extractNestedCalls(init, builder, info);
                }
            }

            String varName = var.getNameAsString();
            String text = varName + " = " + (var.getInitializer().isPresent() ? var.getInitializer().get().toString() : "default");
            if (text.length() > 200) text = text.substring(0, 200);
            long assignId = builder.addInstruction("assign", text, decl, varName, "", new ArrayList<>());
            varInfo.definingInstrId = assignId;
            if (newInstrId != 0) {
                CfgDataStructures.newInstrForAssign.put(assignId, newInstrId);
            }
            info.localVars.add(varInfo);
        });
    }

    public static void processReturnStmt(ReturnStmt stmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        if (stmt.getExpression().isPresent()) {
            extractNestedCalls(stmt.getExpression().get(), builder, info);
        }
        String text = stmt.toString().trim();
        builder.addInstruction("return", text, stmt);
        builder.setTerminatorReturn();
        builder.startBB("after_return");
    }

    public static void processIfStmt(IfStmt ifStmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        Expression condition = ifStmt.getCondition();
        extractNestedCalls(condition, builder, info);
        String condText = condition.toString().trim();
        if (condText.length() > 200) condText = condText.substring(0, 200);
        builder.addInstruction("condition", condText, condition);

        long thenBBId = builder.nextBBId("if_then");
        long mergeBBId = builder.nextBBId("if_merge");

        boolean hasElse = ifStmt.getElseStmt().isPresent();
        long elseBBId = hasElse ? builder.nextBBId("if_else") : mergeBBId;

        builder.setTerminatorBranch(condText, thenBBId, elseBBId);

        builder.startBB("if_then");
        builder.currentBB().id = thenBBId;

        Statement thenBody = ifStmt.getThenStmt();
        if (thenBody.isBlockStmt()) {
            processBlock(thenBody.asBlockStmt(), builder, info);
        } else {
            processStatement(thenBody, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(mergeBBId);
        }
        builder.startBB("if_then_end");

        if (hasElse) {
            builder.currentBB().id = elseBBId;
            Statement elseBody = ifStmt.getElseStmt().get();
            if (elseBody.isBlockStmt()) {
                processBlock(elseBody.asBlockStmt(), builder, info);
            } else {
                processStatement(elseBody, builder, info);
            }
            if (builder.currentBB().terminatorType.isEmpty()) {
                builder.setTerminatorJump(mergeBBId);
            }
            builder.startBB("if_else_end");
        }

        builder.currentBB().id = mergeBBId;
    }

    public static void processForStmt(ForStmt forStmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        if (!forStmt.getInitialization().isEmpty()) {
            forStmt.getInitialization().forEach(init -> {
                if (init.isVariableDeclarationExpr()) {
                    processVarDecl(init.asVariableDeclarationExpr(), builder, info);
                } else if (init.isAssignExpr()) {
                    extractNestedCalls(init.asAssignExpr().getValue(), builder, info);
                    String text = init.toString().trim();
                    builder.addInstruction("assign", text, init);
                }
            });
        }

        long headerBBId = builder.nextBBId("for_header");
        long bodyBBId = builder.nextBBId("for_body");
        long updateBBId = builder.nextBBId("for_update");
        long exitBBId = builder.nextBBId("for_exit");

        builder.setTerminatorJump(headerBBId);

        builder.startBB("for_header");
        builder.currentBB().id = headerBBId;

        if (forStmt.getCompare().isPresent()) {
            Expression cond = forStmt.getCompare().get();
            extractNestedCalls(cond, builder, info);
            String condText = cond.toString().trim();
            builder.addInstruction("condition", condText, cond);
            builder.setTerminatorBranch(condText, bodyBBId, exitBBId);
        } else {
            builder.setTerminatorJump(bodyBBId);
        }

        builder.startBB("for_body");
        builder.currentBB().id = bodyBBId;

        Statement body = forStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(updateBBId);
        }

        builder.startBB("for_update");
        builder.currentBB().id = updateBBId;

        if (!forStmt.getUpdate().isEmpty()) {
            forStmt.getUpdate().forEach(upd -> {
                String text = upd.toString().trim();
                builder.addInstruction("other", text, upd);
            });
        }

        builder.setTerminatorJump(headerBBId);

        builder.startBB("for_exit");
        builder.currentBB().id = exitBBId;
    }

    public static void processWhileStmt(WhileStmt whileStmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        long headerBBId = builder.nextBBId("while_header");
        long bodyBBId = builder.nextBBId("while_body");
        long exitBBId = builder.nextBBId("while_exit");

        builder.setTerminatorJump(headerBBId);

        builder.startBB("while_header");
        builder.currentBB().id = headerBBId;

        Expression cond = whileStmt.getCondition();
        extractNestedCalls(cond, builder, info);
        String condText = cond.toString().trim();
        builder.addInstruction("condition", condText, cond);
        builder.setTerminatorBranch(condText, bodyBBId, exitBBId);

        builder.startBB("while_body");
        builder.currentBB().id = bodyBBId;

        Statement body = whileStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(headerBBId);
        }

        builder.startBB("while_exit");
        builder.currentBB().id = exitBBId;
    }

    public static void processDoStmt(DoStmt doStmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        long bodyBBId = builder.nextBBId("do_body");
        long condBBId = builder.nextBBId("do_cond");
        long exitBBId = builder.nextBBId("do_exit");

        builder.setTerminatorJump(bodyBBId);

        builder.startBB("do_body");
        builder.currentBB().id = bodyBBId;

        Statement body = doStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(condBBId);
        }

        builder.startBB("do_cond");
        builder.currentBB().id = condBBId;

        Expression cond = doStmt.getCondition();
        extractNestedCalls(cond, builder, info);
        String condText = cond.toString().trim();
        builder.addInstruction("condition", condText, cond);
        builder.setTerminatorBranch(condText, bodyBBId, exitBBId);

        builder.startBB("do_exit");
        builder.currentBB().id = exitBBId;
    }

    public static void processForeachStmt(ForEachStmt foreachStmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        long headerBBId = builder.nextBBId("foreach_header");
        long bodyBBId = builder.nextBBId("foreach_body");
        long exitBBId = builder.nextBBId("foreach_exit");

        String varText = foreachStmt.getVariable().toString().trim();
        builder.addInstruction("assign", varText, foreachStmt.getVariable());

        builder.setTerminatorJump(headerBBId);

        builder.startBB("foreach_header");
        builder.currentBB().id = headerBBId;
        builder.addInstruction("condition", "hasNext()", foreachStmt.getIterable());
        builder.setTerminatorBranch("hasNext()", bodyBBId, exitBBId);

        builder.startBB("foreach_body");
        builder.currentBB().id = bodyBBId;

        Statement body = foreachStmt.getBody();
        if (body.isBlockStmt()) {
            processBlock(body.asBlockStmt(), builder, info);
        } else {
            processStatement(body, builder, info);
        }

        if (builder.currentBB().terminatorType.isEmpty()) {
            builder.setTerminatorJump(headerBBId);
        }

        builder.startBB("foreach_exit");
        builder.currentBB().id = exitBBId;
    }

    public static void processSwitchStmt(SwitchStmt switchStmt, CfgBuilder builder, CfgDataStructures.FunctionCfgInfo info) {
        Expression selector = switchStmt.getSelector();
        extractNestedCalls(selector, builder, info);
        String selectorText = selector.toString().trim();
        builder.addInstruction("condition", selectorText, selector);

        for (SwitchEntry entry : switchStmt.getEntries()) {
            long caseBBId = builder.nextBBId("switch_case");
            builder.setTerminatorJump(caseBBId);

            builder.startBB("switch_case");
            builder.currentBB().id = caseBBId;

            for (Statement s : entry.getStatements()) {
                processStatement(s, builder, info);
            }
        }

        long exitBBId = builder.nextBBId("switch_exit");
        builder.startBB("switch_exit");
        builder.currentBB().id = exitBBId;
    }
}
