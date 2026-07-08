#include "stmt_processor.h"
#include "cfg_utils.h"

FunctionCfgInfo* g_currentFuncInfo = nullptr;

CXCursor getChildByKind(CXCursor parent, CXCursorKind targetKind, int skipCount) {
    struct ChildData {
        CXCursorKind targetKind;
        int skipCount;
        int matchCount;
        CXCursor result;
    };
    ChildData data{targetKind, skipCount, 0, clang_getNullCursor()};

    clang_visitChildren(parent, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* cd = static_cast<ChildData*>(d);
        if (clang_getCursorKind(cursor) == cd->targetKind) {
            if (cd->matchCount == cd->skipCount) {
                cd->result = cursor;
                return CXChildVisit_Break;
            }
            cd->matchCount++;
        }
        return CXChildVisit_Continue;
    }, &data);

    return data.result;
}

CXCursor getIfCondition(CXCursor ifStmt) {
    return getChildByKind(ifStmt, CXCursor_BinaryOperator, 0);
}

CXCursor getIfThenBody(CXCursor ifStmt) {
    struct IfBodyData {
        CXCursor condition;
        CXCursor thenBody;
        CXCursor elseBody;
        int compoundCount;
    };
    IfBodyData data{clang_getNullCursor(), clang_getNullCursor(), clang_getNullCursor(), 0};

    clang_visitChildren(ifStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* bd = static_cast<IfBodyData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_BinaryOperator || kind == CXCursor_UnaryOperator || kind == CXCursor_CallExpr) {
            if (clang_Cursor_isNull(bd->condition)) {
                bd->condition = cursor;
            }
        } else if (kind == CXCursor_CompoundStmt) {
            bd->compoundCount++;
            if (bd->compoundCount == 1) {
                bd->thenBody = cursor;
            } else if (bd->compoundCount == 2) {
                bd->elseBody = cursor;
            }
        } else if (kind == CXCursor_ReturnStmt || kind == CXCursor_IfStmt || kind == CXCursor_ForStmt || kind == CXCursor_WhileStmt || kind == CXCursor_DoStmt) {
            if (clang_Cursor_isNull(bd->thenBody)) {
                bd->thenBody = cursor;
            } else if (clang_Cursor_isNull(bd->elseBody)) {
                bd->elseBody = cursor;
            }
        }

        return CXChildVisit_Continue;
    }, &data);

    return data.thenBody;
}

CXCursor getIfElseBody(CXCursor ifStmt) {
    struct IfElseData {
        CXCursor elseBody;
        int compoundCount;
    };
    IfElseData data{clang_getNullCursor(), 0};

    clang_visitChildren(ifStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* ed = static_cast<IfElseData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_CompoundStmt) {
            ed->compoundCount++;
            if (ed->compoundCount == 2) {
                ed->elseBody = cursor;
                return CXChildVisit_Break;
            }
        } else if (kind == CXCursor_ReturnStmt || kind == CXCursor_IfStmt) {
            if (ed->compoundCount >= 1) {
                ed->elseBody = cursor;
                return CXChildVisit_Break;
            }
            ed->compoundCount++;
        }

        return CXChildVisit_Continue;
    }, &data);

    return data.elseBody;
}

CXCursor getWhileCondition(CXCursor whileStmt) {
    return getChildByKind(whileStmt, CXCursor_BinaryOperator, 0);
}

CXCursor getWhileBody(CXCursor whileStmt) {
    return getChildByKind(whileStmt, CXCursor_CompoundStmt, 0);
}

CXCursor getForBody(CXCursor forStmt) {
    return getChildByKind(forStmt, CXCursor_CompoundStmt, 0);
}

CXCursor getForCondition(CXCursor forStmt) {
    struct ForCondData {
        CXCursor condition;
        bool foundInit;
    };
    ForCondData data{clang_getNullCursor(), false};

    clang_visitChildren(forStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* fd = static_cast<ForCondData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_DeclStmt || kind == CXCursor_BinaryOperator || kind == CXCursor_UnaryOperator || kind == CXCursor_CallExpr) {
            if (!fd->foundInit) {
                fd->foundInit = true;
                return CXChildVisit_Continue;
            }
            if (clang_Cursor_isNull(fd->condition)) {
                fd->condition = cursor;
                return CXChildVisit_Break;
            }
        }

        return CXChildVisit_Continue;
    }, &data);

    return data.condition;
}

CXCursor getForInit(CXCursor forStmt) {
    struct ForInitData {
        CXCursor init;
    };
    ForInitData data{clang_getNullCursor()};

    clang_visitChildren(forStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* fd = static_cast<ForInitData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_DeclStmt || kind == CXCursor_BinaryOperator || kind == CXCursor_UnaryOperator || kind == CXCursor_CallExpr) {
            fd->init = cursor;
            return CXChildVisit_Break;
        }

        return CXChildVisit_Continue;
    }, &data);

    return data.init;
}

CXCursor getForIncrement(CXCursor forStmt) {
    struct ForIncrData {
        CXCursor increment;
        int exprCount;
    };
    ForIncrData data{clang_getNullCursor(), 0};

    clang_visitChildren(forStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* fd = static_cast<ForIncrData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_BinaryOperator || kind == CXCursor_UnaryOperator || kind == CXCursor_CallExpr) {
            fd->exprCount++;
            if (fd->exprCount == 2) {
                fd->increment = cursor;
                return CXChildVisit_Break;
            }
        }

        return CXChildVisit_Continue;
    }, &data);

    return data.increment;
}

struct NestedCallCollector {
    std::vector<std::pair<std::string, CXSourceRange>> calls;
    std::set<unsigned long long> visited;
};

static CXChildVisitResult collectNestedCallsVisitor(CXCursor cursor, CXCursor parent, CXClientData data) {
    auto* collector = static_cast<NestedCallCollector*>(data);
    CXCursorKind kind = clang_getCursorKind(cursor);

    if (kind == CXCursor_CallExpr) {
        CXSourceLocation loc = clang_getCursorLocation(cursor);
        unsigned offset;
        clang_getExpansionLocation(loc, nullptr, nullptr, nullptr, &offset);
        if (collector->visited.find(offset) == collector->visited.end()) {
            collector->visited.insert(offset);
            std::string target = getCallTargetName(cursor);
            if (!target.empty()) {
                collector->calls.push_back({target, clang_getCursorExtent(cursor)});
            }
        }
    }

    clang_visitChildren(cursor, collectNestedCallsVisitor, data);
    return CXChildVisit_Continue;
}

std::vector<std::pair<std::string, CXSourceRange>> extractNestedCalls(CXCursor cursor) {
    NestedCallCollector collector;
    clang_visitChildren(cursor, collectNestedCallsVisitor, &collector);
    return collector.calls;
}

std::vector<std::string> extractCallArgs(CXCursor callExpr) {
    struct ArgData {
        int child_index = 0;
        std::vector<std::string> args;
    };
    ArgData data;
    clang_visitChildren(callExpr, [](CXCursor cursor, CXCursor parent, CXClientData d) -> CXChildVisitResult {
        auto* ad = static_cast<ArgData*>(d);
        if (ad->child_index == 0) {
            ad->child_index++;
            return CXChildVisit_Continue;
        }
        ad->child_index++;
        std::string text = cursorText(cursor);
        if (!text.empty()) {
            ad->args.push_back(text);
        }
        return CXChildVisit_Continue;
    }, &data);
    return data.args;
}

std::vector<std::string> extractVarRefs(CXCursor expr) {
    struct RefData {
        std::vector<std::string> refs;
    };
    RefData data;
    clang_visitChildren(expr, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* rd = static_cast<RefData*>(d);
        if (clang_getCursorKind(cursor) == CXCursor_DeclRefExpr) {
            std::string name = getCursorSpelling(cursor);
            if (!name.empty()) {
                rd->refs.push_back(name);
            }
        }
        return CXChildVisit_Recurse;
    }, &data);
    return data.refs;
}

void buildCfgForCompoundStmt(CXCursor compound, CfgBuilder& builder) {
    CXCursorKind kind = clang_getCursorKind(compound);
    if (kind != CXCursor_CompoundStmt && kind != CXCursor_CompoundStmt) return;

    auto visitChildren = [](CXCursor parent, CfgBuilder& b) {
        struct ChildVisitorData {
            CfgBuilder* builder;
        };
        ChildVisitorData data{&b};

        clang_visitChildren(parent, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
            auto* vd = static_cast<ChildVisitorData*>(d);
            buildCfgForStmt(cursor, *vd->builder);
            return CXChildVisit_Continue;
        }, &data);
    };

    visitChildren(compound, builder);
}

void buildCfgForDeclStmt(CXCursor declStmt, CfgBuilder& builder, FunctionCfgInfo* funcInfo) {
    struct DeclData {
        CfgBuilder* builder;
        std::vector<std::string> initCalls;
        FunctionCfgInfo* funcInfo;
    };
    DeclData data{&builder, {}, funcInfo};

    clang_visitChildren(declStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* dd = static_cast<DeclData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_VarDecl) {
            std::string varName = getCursorSpelling(cursor);

            CXCursor initExpr = clang_Cursor_getVarDeclInitializer(cursor);
            size_t assocNewId = 0;
            if (!clang_isInvalid(initExpr.kind)) {
                CXCursorKind initKind = clang_getCursorKind(initExpr);
                if (initKind == CXCursor_CXXNewExpr) {
                    std::string newType = getTypeSpelling(clang_getCursorType(initExpr));
                    const std::string classPrefix = "class ";
                    const std::string structPrefix = "struct ";
                    if (newType.rfind(classPrefix, 0) == 0) newType = newType.substr(classPrefix.size());
                    if (newType.rfind(structPrefix, 0) == 0) newType = newType.substr(structPrefix.size());
                    std::string newText = "new " + newType;
                    CXSourceRange newRange = clang_getCursorExtent(initExpr);
                    assocNewId = dd->builder->addNewInstruction(newText, newRange, newType);
                    FunctionCfgInfo* fi = dd->funcInfo ? dd->funcInfo : g_currentFuncInfo;
                    if (fi) {
                        std::string heapId = std::to_string(assocNewId);
                        int heapLine = -1, heapCol = -1;
                        CXFile hf; unsigned hl, hc, ho;
                        clang_getSpellingLocation(clang_getRangeStart(newRange), &hf, &hl, &hc, &ho);
                        if (hl > 0) { heapLine = (int)hl - 1; heapCol = (int)hc - 1; }
                        fi->heap_objects.push_back({heapId, newType,
                            std::to_string(heapLine), std::to_string(heapCol)});
                    }
                } else {
                    clang_visitChildren(initExpr, [](CXCursor c, CXCursor, CXClientData d) -> CXChildVisitResult {
                        auto* dd = static_cast<DeclData*>(d);
                        if (clang_getCursorKind(c) == CXCursor_CallExpr) {
                            std::string target = getCallTargetName(c);
                            if (!target.empty()) {
                                std::vector<std::string> callArgs = extractCallArgs(c);
                                CXSourceRange range = clang_getCursorExtent(c);
                                dd->builder->addInstruction("call", target, range, "", target, callArgs);
                                dd->initCalls.push_back(target);
                            }
                        }
                        return CXChildVisit_Recurse;
                    }, dd);
                }
            }

            std::string text = cursorText(cursor);
            CXSourceRange range = clang_getCursorExtent(cursor);
            size_t assignId = dd->builder->addInstruction("assign", text, range, varName, "", std::vector<std::string>{});
            if (!clang_isInvalid(initExpr.kind)) {
                auto refs = extractVarRefs(initExpr);
                for (const auto& r : refs) {
                    dd->builder->addUsedVar(assignId, r);
                }
            }
            FunctionCfgInfo* fi = dd->funcInfo ? dd->funcInfo : g_currentFuncInfo;
            if (fi && !varName.empty()) {
                for (auto& vi : fi->local_vars) {
                    if (vi.name == varName && vi.defining_instr_id == 0) {
                        vi.defining_instr_id = assignId;
                        break;
                    }
                }
                if (assocNewId != 0) {
                    g_newInstrForAssign[assignId] = assocNewId;
                }
            }
        }

        return CXChildVisit_Continue;
    }, &data);
}

void buildCfgForCallExpr(CXCursor callExpr, CfgBuilder& builder) {
    std::string target = getCallTargetName(callExpr);
    if (!target.empty()) {
        auto nestedCalls = extractNestedCalls(callExpr);
        for (auto& [nestedTarget, range] : nestedCalls) {
            builder.addInstruction("call", nestedTarget, range, "", "", std::vector<std::string>{});
        }

        std::vector<std::string> callArgs = extractCallArgs(callExpr);
        CXSourceRange range = clang_getCursorExtent(callExpr);
        builder.addInstruction("call", target, range, "", target, callArgs);
    }
}

void buildCfgForExprStmt(CXCursor exprStmt, CfgBuilder& builder) {
    struct ExprStmtData {
        CfgBuilder* builder;
        bool foundCall;
    };
    ExprStmtData data{&builder, false};

    clang_visitChildren(exprStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* dd = static_cast<ExprStmtData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_CallExpr) {
            buildCfgForCallExpr(cursor, *dd->builder);
            dd->foundCall = true;
        } else if (kind == CXCursor_BinaryOperator || kind == CXCursor_CompoundAssignOperator) {
            auto nestedCalls = extractNestedCalls(cursor);
            for (auto& [target, range] : nestedCalls) {
                dd->builder->addInstruction("call", target, range, "", "", std::vector<std::string>{});
            }
            std::string assignedVar;
            if (kind == CXCursor_BinaryOperator) {
                CXCursor lhs = getChildByKind(cursor, CXCursor_DeclRefExpr, 0);
                if (!clang_Cursor_isNull(lhs)) {
                    assignedVar = getCursorSpelling(lhs);
                }
            }
            std::string text = cursorText(cursor);
            CXSourceRange range = clang_getCursorExtent(cursor);
            dd->builder->addInstruction("assign", text, range, assignedVar, "", std::vector<std::string>{});
            dd->foundCall = true;
        } else if (kind == CXCursor_UnaryOperator) {
            auto nestedCalls = extractNestedCalls(cursor);
            for (auto& [target, range] : nestedCalls) {
                dd->builder->addInstruction("call", target, range, "", "", std::vector<std::string>{});
            }
        }

        return CXChildVisit_Continue;
    }, &data);

    if (!data.foundCall) {
        std::string text = cursorText(exprStmt);
        if (!text.empty()) {
            CXSourceRange range = clang_getCursorExtent(exprStmt);
            builder.addInstruction("other", text, range);
        }
    }
}

void buildCfgForReturnStmt(CXCursor returnStmt, CfgBuilder& builder) {
    struct ReturnData {
        CfgBuilder* builder;
    };
    ReturnData data{&builder};

    clang_visitChildren(returnStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* rd = static_cast<ReturnData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_CallExpr) {
            buildCfgForCallExpr(cursor, *rd->builder);
        } else {
            auto nestedCalls = extractNestedCalls(cursor);
            for (auto& [target, range] : nestedCalls) {
                rd->builder->addInstruction("call", target, range);
            }
        }

        return CXChildVisit_Continue;
    }, &data);

    std::string text = cursorText(returnStmt);
    CXSourceRange range = clang_getCursorExtent(returnStmt);
    builder.addInstruction("return", text, range);
    builder.setTerminatorReturn();
    builder.startBB("after_return");
}

void buildCfgForIfStmt(CXCursor ifStmt, CfgBuilder& builder) {
    CXCursor condition = getIfCondition(ifStmt);
    CXCursor thenBody = getIfThenBody(ifStmt);

    if (!clang_Cursor_isNull(condition)) {
        auto condCalls = extractNestedCalls(condition);
        for (auto& [target, range] : condCalls) {
            builder.addInstruction("call", target, range);
        }

        std::string condText = cursorText(condition);
        CXSourceRange condRange = clang_getCursorExtent(condition);
        builder.addInstruction("condition", condText, condRange);
    }

    size_t thenBBId = builder.nextBBId("if_then");
    size_t elseBBId = 0;
    size_t mergeBBId = builder.nextBBId("if_merge");

    CXCursor elseBody = getIfElseBody(ifStmt);
    bool hasElse = !clang_Cursor_isNull(elseBody);

    if (hasElse) {
        elseBBId = builder.nextBBId("if_else");
    }

    std::string condText = clang_Cursor_isNull(condition) ? "" : cursorText(condition);
    if (hasElse) {
        builder.setTerminatorBranch(condText, thenBBId, elseBBId);
    } else {
        builder.setTerminatorBranch(condText, thenBBId, mergeBBId);
    }

    builder.startBB("if_then");
    builder.currentBB().id = thenBBId;

    if (!clang_Cursor_isNull(thenBody)) {
        if (clang_getCursorKind(thenBody) == CXCursor_CompoundStmt) {
            buildCfgForCompoundStmt(thenBody, builder);
        } else {
            buildCfgForStmt(thenBody, builder);
        }
    }

    if (builder.currentBB().terminator_type.empty()) {
        builder.setTerminatorJump(mergeBBId);
    }
    builder.startBB("if_then_end");

    if (hasElse) {
        builder.currentBB().id = elseBBId;
        if (clang_getCursorKind(elseBody) == CXCursor_CompoundStmt) {
            buildCfgForCompoundStmt(elseBody, builder);
        } else {
            buildCfgForStmt(elseBody, builder);
        }
        if (builder.currentBB().terminator_type.empty()) {
            builder.setTerminatorJump(mergeBBId);
        }
        builder.startBB("if_else_end");
    }

    builder.currentBB().id = mergeBBId;
}

void buildCfgForWhileStmt(CXCursor whileStmt, CfgBuilder& builder) {
    CXCursor condition = getWhileCondition(whileStmt);
    CXCursor body = getWhileBody(whileStmt);

    size_t headerBBId = builder.nextBBId("while_header");
    size_t bodyBBId = builder.nextBBId("while_body");
    size_t exitBBId = builder.nextBBId("while_exit");

    builder.setTerminatorJump(headerBBId);
    builder.startBB("while_header");
    builder.currentBB().id = headerBBId;

    auto condCalls = extractNestedCalls(condition);
    for (auto& [target, range] : condCalls) {
        builder.addInstruction("call", target, range);
    }

    std::string condText = cursorText(condition);
    CXSourceRange condRange = clang_getCursorExtent(condition);
    builder.addInstruction("condition", condText, condRange);
    builder.setTerminatorBranch(condText, bodyBBId, exitBBId);

    builder.startBB("while_body");
    builder.currentBB().id = bodyBBId;

    if (clang_getCursorKind(body) == CXCursor_CompoundStmt) {
        buildCfgForCompoundStmt(body, builder);
    } else {
        buildCfgForStmt(body, builder);
    }

    if (builder.currentBB().terminator_type.empty()) {
        builder.setTerminatorJump(headerBBId);
    }

    builder.startBB("while_exit");
    builder.currentBB().id = exitBBId;
}

void buildCfgForDoStmt(CXCursor doStmt, CfgBuilder& builder) {
    CXCursor body;
    CXCursor condition;

    struct DoData {
        CXCursor* body;
        CXCursor* condition;
    };
    DoData data{&body, &condition};

    clang_visitChildren(doStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* dd = static_cast<DoData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);
        if (dd->body->kind == CXCursor_FirstInvalid) {
            *dd->body = cursor;
        } else if (dd->condition->kind == CXCursor_FirstInvalid) {
            *dd->condition = cursor;
        }
        return CXChildVisit_Continue;
    }, &data);

    size_t bodyBBId = builder.nextBBId("do_body");
    size_t condBBId = builder.nextBBId("do_cond");
    size_t exitBBId = builder.nextBBId("do_exit");

    builder.setTerminatorJump(bodyBBId);

    builder.startBB("do_body");
    builder.currentBB().id = bodyBBId;

    if (clang_getCursorKind(body) == CXCursor_CompoundStmt) {
        buildCfgForCompoundStmt(body, builder);
    } else {
        buildCfgForStmt(body, builder);
    }

    if (builder.currentBB().terminator_type.empty()) {
        builder.setTerminatorJump(condBBId);
    }

    builder.startBB("do_cond");
    builder.currentBB().id = condBBId;

    auto condCalls = extractNestedCalls(condition);
    for (auto& [target, range] : condCalls) {
        builder.addInstruction("call", target, range);
    }

    std::string condText = cursorText(condition);
    CXSourceRange condRange = clang_getCursorExtent(condition);
    builder.addInstruction("condition", condText, condRange);
    builder.setTerminatorBranch(condText, bodyBBId, exitBBId);

    builder.startBB("do_exit");
    builder.currentBB().id = exitBBId;
}

void buildCfgForForStmt(CXCursor forStmt, CfgBuilder& builder) {
    CXCursor init = getForInit(forStmt);

    size_t headerBBId = builder.nextBBId("for_header");
    size_t bodyBBId = builder.nextBBId("for_body");
    size_t updateBBId = builder.nextBBId("for_update");
    size_t exitBBId = builder.nextBBId("for_exit");

    if (!clang_Cursor_isNull(init)) {
        CXCursorKind initKind = clang_getCursorKind(init);
        if (initKind == CXCursor_DeclStmt) {
            buildCfgForDeclStmt(init, builder, nullptr);
        } else {
            buildCfgForExprStmt(init, builder);
        }
    }

    builder.setTerminatorJump(headerBBId);

    builder.startBB("for_header");
    builder.currentBB().id = headerBBId;

    CXCursor condition = getForCondition(forStmt);
    if (!clang_Cursor_isNull(condition)) {
        auto condCalls = extractNestedCalls(condition);
        for (auto& [target, range] : condCalls) {
            builder.addInstruction("call", target, range);
        }
        std::string condText = cursorText(condition);
        CXSourceRange condRange = clang_getCursorExtent(condition);
        builder.addInstruction("condition", condText, condRange);
        builder.setTerminatorBranch(condText, bodyBBId, exitBBId);
    } else {
        builder.setTerminatorJump(bodyBBId);
    }

    builder.startBB("for_body");
    builder.currentBB().id = bodyBBId;

    CXCursor body = getForBody(forStmt);
    if (!clang_Cursor_isNull(body)) {
        if (clang_getCursorKind(body) == CXCursor_CompoundStmt) {
            buildCfgForCompoundStmt(body, builder);
        } else {
            buildCfgForStmt(body, builder);
        }
    }

    if (builder.currentBB().terminator_type.empty()) {
        builder.setTerminatorJump(updateBBId);
    }

    builder.startBB("for_update");
    builder.currentBB().id = updateBBId;

    CXCursor increment = getForIncrement(forStmt);
    if (!clang_Cursor_isNull(increment)) {
        buildCfgForExprStmt(increment, builder);
    }

    builder.setTerminatorJump(headerBBId);

    builder.startBB("for_exit");
    builder.currentBB().id = exitBBId;
}

void buildCfgForStmt(CXCursor stmt, CfgBuilder& builder) {
    CXCursorKind kind = clang_getCursorKind(stmt);

    switch (kind) {
        case CXCursor_CompoundStmt:
            buildCfgForCompoundStmt(stmt, builder);
            break;
        case CXCursor_DeclStmt:
            buildCfgForDeclStmt(stmt, builder, nullptr);
            break;
        case CXCursor_CallExpr:
            buildCfgForCallExpr(stmt, builder);
            break;
        case CXCursor_ReturnStmt:
            buildCfgForReturnStmt(stmt, builder);
            break;
        case CXCursor_IfStmt:
            buildCfgForIfStmt(stmt, builder);
            break;
        case CXCursor_WhileStmt:
            buildCfgForWhileStmt(stmt, builder);
            break;
        case CXCursor_DoStmt:
            buildCfgForDoStmt(stmt, builder);
            break;
        case CXCursor_ForStmt:
            buildCfgForForStmt(stmt, builder);
            break;
        case CXCursor_BreakStmt:
            builder.setTerminatorUnreachable();
            builder.startBB("after_break");
            break;
        case CXCursor_ContinueStmt:
            builder.setTerminatorUnreachable();
            builder.startBB("after_continue");
            break;
        case CXCursor_NullStmt:
            break;
        default: {
            if (kind == CXCursor_UnexposedStmt) {
                buildCfgForExprStmt(stmt, builder);
            } else {
                std::string text = cursorText(stmt);
                if (!text.empty()) {
                    CXSourceRange range = clang_getCursorExtent(stmt);
                    builder.addInstruction("other", text, range);
                }
            }
            break;
        }
    }
}

void buildCfgForFunction(CXCursor funcDecl, FunctionCfgInfo& cfgInfo) {
    CfgBuilder builder(cfgInfo.signature);
    g_currentFuncInfo = &cfgInfo;

    builder.startBB("entry");
    cfgInfo.entry_bb = builder.currentBB().id;

    CXCursor body;
    struct FuncBodyData {
        CXCursor* body;
    };
    FuncBodyData data{&body};

    clang_visitChildren(funcDecl, [](CXCursor cursor, CXCursor parent, CXClientData d) -> CXChildVisitResult {
        auto* fd = static_cast<FuncBodyData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);
        if (kind == CXCursor_CompoundStmt) {
            *fd->body = cursor;
        }
        return CXChildVisit_Continue;
    }, &data);

    if (!clang_isInvalid(body.kind)) {
        clang_visitChildren(body, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
            auto* info = static_cast<FunctionCfgInfo*>(d);
            if (clang_getCursorKind(cursor) == CXCursor_VarDecl) {
                std::string varName = getCursorSpelling(cursor);
                CXType varType = clang_getCursorType(cursor);
                std::string varTypeName = getTypeSpelling(varType);
                if (!varName.empty()) {
                    VarInfo vi;
                    vi.name = varName;
                    vi.type = varTypeName;
                    CXSourceRange nr = clang_getCursorExtent(cursor);
                    CXFile sf; unsigned sl, sc, so;
                    clang_getSpellingLocation(clang_getRangeStart(nr), &sf, &sl, &sc, &so);
                    if (sl > 0) {
                        vi.start_line = (int)sl - 1;
                        vi.start_column = (int)sc - 1;
                        vi.end_line = vi.start_line;
                        vi.end_column = vi.start_column + (int)varName.size();
                    }
                    info->local_vars.push_back(std::move(vi));
                }
            }
            return CXChildVisit_Recurse;
        }, &cfgInfo);
    }

    if (!clang_isInvalid(body.kind)) {
        buildCfgForCompoundStmt(body, builder);
    }

    auto blocks = builder.finish();
    cfgInfo.blocks = std::move(blocks);
}
