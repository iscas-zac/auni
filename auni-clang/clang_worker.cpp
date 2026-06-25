#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>
#include <set>
#include <map>
#include <fstream>
#include <sstream>
#include <algorithm>

#include "clang-c/Index.h"

#include "generated/aunic.grpc.pb.h"
#include <grpcpp/grpcpp.h>

// Workaround: conda-forge libgrpc references absl::Mutex::Dtor() as an external
// symbol, but libabseil declares it inline. Provide the missing definition.
namespace absl {
ABSL_NAMESPACE_BEGIN
void Mutex::Dtor() {}
ABSL_NAMESPACE_END
}

#define AUNI_CLANG_WORKER_VERSION "0.3.0"

struct Location {
    unsigned line;
    unsigned column;
    unsigned offset;
};

struct InstructionInfo {
    std::string id;
    std::string kind;
    std::string text;
    Location start;
    Location end;
    bool has_location;
};

struct BasicBlockInfo {
    std::string id;
    std::string label;
    std::vector<InstructionInfo> instructions;
    std::string terminator_type;
    std::string terminator_condition;
    std::string terminator_true_bb;
    std::string terminator_false_bb;
    std::string terminator_jump_target;
};

struct FunctionCfgInfo {
    std::string name;
    std::string signature;
    std::string return_type;
    std::vector<std::pair<std::string, std::string>> parameters;
    std::vector<std::string> calls;
    std::string source_file;
    bool is_method;
    std::string class_name;
    std::string entry_bb;
    std::vector<BasicBlockInfo> blocks;
};

struct ParseState {
    std::string main_file;
    std::vector<FunctionCfgInfo> functions;
};

class CfgBuilder {
public:
    CfgBuilder(const std::string& funcSig)
        : funcSig_(funcSig), bbCounter_(0), instrCounter_(0) {}

    std::string nextBBId(const std::string& hint) {
        return funcSig_ + "__BB" + std::to_string(bbCounter_++) + "_" + hint;
    }

    std::string nextInstrId(const std::string& kind) {
        return funcSig_ + "__i" + std::to_string(instrCounter_++) + "_" + kind;
    }

    BasicBlockInfo& currentBB() { return currentBB_; }
    bool hasCurrentBB() const { return hasCurrentBB_; }

    void startBB(const std::string& hint) {
        if (hasCurrentBB_ && !currentBB_.instructions.empty()) {
            if (currentBB_.terminator_type.empty()) {
                currentBB_.terminator_type = "jump";
                currentBB_.terminator_jump_target = "";
            }
            finishedBlocks_.push_back(std::move(currentBB_));
        }
        currentBB_ = BasicBlockInfo();
        currentBB_.id = nextBBId(hint);
        currentBB_.label = hint;
        hasCurrentBB_ = true;
    }

    void finishCurrentBB() {
        if (hasCurrentBB_) {
            finishedBlocks_.push_back(std::move(currentBB_));
            currentBB_ = BasicBlockInfo();
            hasCurrentBB_ = false;
        }
    }

    void setTerminatorJump(const std::string& target) {
        currentBB_.terminator_type = "jump";
        currentBB_.terminator_jump_target = target;
    }

    void setTerminatorBranch(const std::string& condition,
                              const std::string& trueBB,
                              const std::string& falseBB) {
        currentBB_.terminator_type = "branch";
        currentBB_.terminator_condition = condition;
        currentBB_.terminator_true_bb = trueBB;
        currentBB_.terminator_false_bb = falseBB;
    }

    void setTerminatorReturn() {
        currentBB_.terminator_type = "return";
    }

    void setTerminatorUnreachable() {
        currentBB_.terminator_type = "unreachable";
    }

    void addInstruction(const std::string& kind, const std::string& text,
                        CXSourceRange range) {
        InstructionInfo instr;
        instr.id = nextInstrId(kind);
        instr.kind = kind;
        instr.text = text;

        CXSourceLocation startLoc = clang_getRangeStart(range);
        CXSourceLocation endLoc = clang_getRangeEnd(range);

        CXFile startFile, endFile;
        clang_getExpansionLocation(startLoc, &startFile, &instr.start.line, &instr.start.column, &instr.start.offset);
        clang_getExpansionLocation(endLoc, &endFile, &instr.end.line, &instr.end.column, &instr.end.offset);
        instr.has_location = (startFile != nullptr);

        if (instr.start.line > 0) { instr.start.line -= 1; }
        if (instr.start.column > 0) { instr.start.column -= 1; }
        if (instr.end.line > 0) { instr.end.line -= 1; }
        if (instr.end.column > 0) { instr.end.column -= 1; }

        currentBB_.instructions.push_back(std::move(instr));
    }

    std::vector<BasicBlockInfo> finish() {
        if (hasCurrentBB_) {
            if (currentBB_.terminator_type.empty()) {
                currentBB_.terminator_type = "return";
            }
            finishedBlocks_.push_back(std::move(currentBB_));
            currentBB_ = BasicBlockInfo();
            hasCurrentBB_ = false;
        }
        return std::move(finishedBlocks_);
    }

    const std::string& funcSig() const { return funcSig_; }

private:
    std::string funcSig_;
    size_t bbCounter_;
    size_t instrCounter_;
    BasicBlockInfo currentBB_;
    bool hasCurrentBB_ = false;
    std::vector<BasicBlockInfo> finishedBlocks_;
};

static std::string escapeJson(const std::string& s) {
    std::string r;
    for (char c : s) {
        switch (c) {
            case '"': r += "\\\""; break;
            case '\\': r += "\\\\"; break;
            case '\n': r += "\\n"; break;
            case '\r': r += "\\r"; break;
            case '\t': r += "\\t"; break;
            default: r += c;
        }
    }
    return r;
}

static std::string getCursorSpelling(CXCursor cursor) {
    CXString str = clang_getCursorSpelling(cursor);
    std::string result(clang_getCString(str));
    clang_disposeString(str);
    return result;
}

static std::string getTypeSpelling(CXType type) {
    CXString str = clang_getTypeSpelling(type);
    std::string result(clang_getCString(str));
    clang_disposeString(str);
    return result;
}

static std::string getCursorKindSpelling(CXCursorKind kind) {
    CXString str = clang_getCursorKindSpelling(kind);
    std::string result(clang_getCString(str));
    clang_disposeString(str);
    return result;
}

static std::string getFileFromLocation(CXSourceLocation loc) {
    CXFile file;
    unsigned line, col, offset;
    clang_getExpansionLocation(loc, &file, &line, &col, &offset);
    if (!file) return "";
    CXString fileName = clang_getFileName(file);
    std::string result(clang_getCString(fileName));
    clang_disposeString(fileName);
    return result;
}

static bool isInMainFile(CXSourceLocation loc, const std::string& mainFile) {
    std::string file = getFileFromLocation(loc);
    if (file.empty()) return false;
    return file == mainFile || file.find(mainFile) != std::string::npos;
}

static std::string cursorText(CXCursor cursor) {
    CXSourceRange range = clang_getCursorExtent(cursor);
    CXSourceLocation start = clang_getRangeStart(range);
    CXSourceLocation end = clang_getRangeEnd(range);

    unsigned startOffset, endOffset;
    CXFile file;
    clang_getExpansionLocation(start, &file, nullptr, nullptr, &startOffset);
    clang_getExpansionLocation(end, nullptr, nullptr, nullptr, &endOffset);

    if (!file || startOffset >= endOffset) return "";

    CXString fileName = clang_getFileName(file);
    std::string filePath(clang_getCString(fileName));
    clang_disposeString(fileName);

    std::ifstream ifs(filePath, std::ios::binary);
    if (!ifs.is_open()) return "";

    ifs.seekg(startOffset);
    size_t len = endOffset - startOffset;
    std::string text(len, '\0');
    ifs.read(&text[0], len);

    while (!text.empty() && (text.back() == '\n' || text.back() == '\r' || text.back() == ' ' || text.back() == '\t')) {
        text.pop_back();
    }
    return text;
}

static std::string getCallTargetName(CXCursor callExpr) {
    CXCursor referenced = clang_getCursorReferenced(callExpr);
    if (clang_isInvalid(referenced.kind) == 0) {
        std::string name = getCursorSpelling(referenced);
        if (!name.empty()) {
            CXCursorKind refKind = clang_getCursorKind(referenced);
            if (refKind == CXCursor_CXXMethod || refKind == CXCursor_Constructor || refKind == CXCursor_Destructor) {
                CXCursor parentClass = clang_getCursorSemanticParent(referenced);
                std::string className = getCursorSpelling(parentClass);
                if (!className.empty()) {
                    name = className + "::" + name;
                }
            }
            CXType funcType = clang_getCursorType(referenced);
            int numArgs = clang_getNumArgTypes(funcType);
            std::string sig = name + "(";
            for (int i = 0; i < numArgs; ++i) {
                if (i > 0) sig += ",";
                CXType argType = clang_getArgType(funcType, i);
                sig += getTypeSpelling(argType);
            }
            sig += ")";
            CXType retType = clang_getCursorResultType(referenced);
            if (retType.kind != CXType_Invalid) {
                sig += ":" + getTypeSpelling(retType);
            }
            return sig;
        }
    }
    return getCursorSpelling(callExpr);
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

static std::vector<std::pair<std::string, CXSourceRange>> extractNestedCalls(CXCursor cursor) {
    NestedCallCollector collector;
    clang_visitChildren(cursor, collectNestedCallsVisitor, &collector);
    return collector.calls;
}

struct CallCollector {
    std::vector<std::string> calls;
};

static CXChildVisitResult collectCallsVisitor(CXCursor cursor, CXCursor parent, CXClientData data) {
    auto* collector = static_cast<CallCollector*>(data);
    CXCursorKind kind = clang_getCursorKind(cursor);

    if (kind == CXCursor_CallExpr) {
        std::string target = getCallTargetName(cursor);
        if (!target.empty()) {
            collector->calls.push_back(target);
        }
    }

    clang_visitChildren(cursor, collectCallsVisitor, data);
    return CXChildVisit_Continue;
}

static CXCursor getChildByKind(CXCursor parent, CXCursorKind targetKind, int skipCount = 0) {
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

static CXCursor getIfCondition(CXCursor ifStmt) {
    return getChildByKind(ifStmt, CXCursor_BinaryOperator, 0);
}

static CXCursor getIfThenBody(CXCursor ifStmt) {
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

static CXCursor getIfElseBody(CXCursor ifStmt) {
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

static CXCursor getWhileCondition(CXCursor whileStmt) {
    return getChildByKind(whileStmt, CXCursor_BinaryOperator, 0);
}

static CXCursor getWhileBody(CXCursor whileStmt) {
    return getChildByKind(whileStmt, CXCursor_CompoundStmt, 0);
}

static CXCursor getForBody(CXCursor forStmt) {
    return getChildByKind(forStmt, CXCursor_CompoundStmt, 0);
}

static CXCursor getForCondition(CXCursor forStmt) {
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

static CXCursor getForInit(CXCursor forStmt) {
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

static CXCursor getForIncrement(CXCursor forStmt) {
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

static void buildCfgForStmt(CXCursor stmt, CfgBuilder& builder);

static void buildCfgForCompoundStmt(CXCursor compound, CfgBuilder& builder) {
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

static void buildCfgForDeclStmt(CXCursor declStmt, CfgBuilder& builder) {
    struct DeclData {
        CfgBuilder* builder;
        std::vector<std::string> initCalls;
    };
    DeclData data{&builder, {}};

    clang_visitChildren(declStmt, [](CXCursor cursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        auto* dd = static_cast<DeclData*>(d);
        CXCursorKind kind = clang_getCursorKind(cursor);

        if (kind == CXCursor_VarDecl) {
            CXCursor initExpr = clang_Cursor_getVarDeclInitializer(cursor);
            if (!clang_isInvalid(initExpr.kind)) {
                auto nestedCalls = extractNestedCalls(initExpr);
                for (auto& [target, range] : nestedCalls) {
                    dd->builder->addInstruction("call", target, range);
                    dd->initCalls.push_back(target);
                }
            }

            std::string text = cursorText(cursor);
            CXSourceRange range = clang_getCursorExtent(cursor);
            dd->builder->addInstruction("assign", text, range);
        }

        return CXChildVisit_Continue;
    }, &data);
}

static void buildCfgForCallExpr(CXCursor callExpr, CfgBuilder& builder) {
    std::string target = getCallTargetName(callExpr);
    if (!target.empty()) {
        auto nestedCalls = extractNestedCalls(callExpr);
        for (auto& [nestedTarget, range] : nestedCalls) {
            builder.addInstruction("call", nestedTarget, range);
        }

        CXSourceRange range = clang_getCursorExtent(callExpr);
        builder.addInstruction("call", target, range);
    }
}

static void buildCfgForExprStmt(CXCursor exprStmt, CfgBuilder& builder) {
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
                dd->builder->addInstruction("call", target, range);
            }
            std::string text = cursorText(cursor);
            CXSourceRange range = clang_getCursorExtent(cursor);
            dd->builder->addInstruction("assign", text, range);
            dd->foundCall = true;
        } else if (kind == CXCursor_UnaryOperator) {
            auto nestedCalls = extractNestedCalls(cursor);
            for (auto& [target, range] : nestedCalls) {
                dd->builder->addInstruction("call", target, range);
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

static void buildCfgForReturnStmt(CXCursor returnStmt, CfgBuilder& builder) {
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

static void buildCfgForIfStmt(CXCursor ifStmt, CfgBuilder& builder) {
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

    std::string thenBBId = builder.nextBBId("if_then");
    std::string elseBBId;
    std::string mergeBBId = builder.nextBBId("if_merge");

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

static void buildCfgForWhileStmt(CXCursor whileStmt, CfgBuilder& builder) {
    CXCursor condition = getWhileCondition(whileStmt);
    CXCursor body = getWhileBody(whileStmt);

    std::string headerBBId = builder.nextBBId("while_header");
    std::string bodyBBId = builder.nextBBId("while_body");
    std::string exitBBId = builder.nextBBId("while_exit");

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

static void buildCfgForDoStmt(CXCursor doStmt, CfgBuilder& builder) {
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

    std::string bodyBBId = builder.nextBBId("do_body");
    std::string condBBId = builder.nextBBId("do_cond");
    std::string exitBBId = builder.nextBBId("do_exit");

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

static void buildCfgForForStmt(CXCursor forStmt, CfgBuilder& builder) {
    CXCursor init = getForInit(forStmt);

    std::string headerBBId = builder.nextBBId("for_header");
    std::string bodyBBId = builder.nextBBId("for_body");
    std::string updateBBId = builder.nextBBId("for_update");
    std::string exitBBId = builder.nextBBId("for_exit");

    if (!clang_Cursor_isNull(init)) {
        CXCursorKind initKind = clang_getCursorKind(init);
        if (initKind == CXCursor_DeclStmt) {
            buildCfgForDeclStmt(init, builder);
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

static void buildCfgForStmt(CXCursor stmt, CfgBuilder& builder) {
    CXCursorKind kind = clang_getCursorKind(stmt);

    switch (kind) {
        case CXCursor_CompoundStmt:
            buildCfgForCompoundStmt(stmt, builder);
            break;
        case CXCursor_DeclStmt:
            buildCfgForDeclStmt(stmt, builder);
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

static void buildCfgForFunction(CXCursor funcDecl, FunctionCfgInfo& cfgInfo) {
    CfgBuilder builder(cfgInfo.signature);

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
        buildCfgForCompoundStmt(body, builder);
    }

    auto blocks = builder.finish();
    cfgInfo.blocks = std::move(blocks);
}

static CXChildVisitResult visitTopLevel(CXCursor cursor, CXCursor parent, CXClientData data) {
    auto* state = static_cast<ParseState*>(data);
    CXCursorKind kind = clang_getCursorKind(cursor);

    bool isFunction = (kind == CXCursor_FunctionDecl);
    bool isMethod = (kind == CXCursor_CXXMethod || kind == CXCursor_Constructor || kind == CXCursor_Destructor);

    if (isFunction || isMethod) {
        if (!clang_isCursorDefinition(cursor)) {
            return CXChildVisit_Continue;
        }

        CXSourceLocation loc = clang_getCursorLocation(cursor);
        if (!isInMainFile(loc, state->main_file)) {
            return CXChildVisit_Continue;
        }

        FunctionCfgInfo info;
        info.name = getCursorSpelling(cursor);
        info.is_method = isMethod;
        info.source_file = getFileFromLocation(loc);

        CXType resultType = clang_getCursorResultType(cursor);
        info.return_type = getTypeSpelling(resultType);

        if (isMethod) {
            CXCursor parentClass = clang_getCursorSemanticParent(cursor);
            info.class_name = getCursorSpelling(parentClass);
        }

        int numArgs = clang_Cursor_getNumArguments(cursor);
        for (int i = 0; i < numArgs; ++i) {
            CXCursor argCursor = clang_Cursor_getArgument(cursor, i);
            std::string argName = getCursorSpelling(argCursor);
            CXType argType = clang_getArgType(resultType, i);
            if (argType.kind == CXType_Invalid) {
                argType = clang_getCursorType(argCursor);
            }
            std::string argTypeName = getTypeSpelling(argType);
            info.parameters.push_back({argName, argTypeName});
        }

        std::string params;
        for (size_t i = 0; i < info.parameters.size(); ++i) {
            if (i > 0) params += ",";
            params += info.parameters[i].second;
        }
        info.signature = info.name + "(" + params + "):" + info.return_type;

        CallCollector callCollector;
        clang_visitChildren(cursor, collectCallsVisitor, &callCollector);
        info.calls = callCollector.calls;

        buildCfgForFunction(cursor, info);

        state->functions.push_back(std::move(info));
    }

    if (kind == CXCursor_Namespace || kind == CXCursor_ClassDecl || kind == CXCursor_StructDecl) {
        clang_visitChildren(cursor, visitTopLevel, data);
    }

    return CXChildVisit_Continue;
}

// Send graph fragments via gRPC to the orchestrator
static bool sendViaGrpc(const ParseState& state, int grpcPort, const std::string& sourceFile) {
    std::string target = "127.0.0.1:" + std::to_string(grpcPort);
    auto channel = grpc::CreateChannel(target, grpc::InsecureChannelCredentials());
    auto stub = aunic::AnalysisOrchestrator::NewStub(channel);

    // Build the fragment data from the parse state
    aunic::GraphFragment fragment;
    fragment.set_trace_id("clang-" + sourceFile);

    for (const auto& func : state.functions) {
        // Function/method node
        auto* node = fragment.add_nodes();
        node->set_id(func.signature);
        node->set_node_type(func.is_method ? "method" : "function");
        (*node->mutable_attributes())["name"] = func.name;
        (*node->mutable_attributes())["return_type"] = func.return_type;
        if (func.is_method) {
            (*node->mutable_attributes())["class"] = func.class_name;
        }
        (*node->mutable_attributes())["source"] = func.source_file;

        // Parameter nodes
        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            auto* pNode = fragment.add_nodes();
            pNode->set_id(func.signature + "#" + std::to_string(pi) + ":" + func.parameters[pi].second);
            pNode->set_node_type("parameter");
            (*pNode->mutable_attributes())["name"] = func.parameters[pi].first;
        }

        // CFG entry node
        std::string cfgEntryId = func.signature + "__cfg_entry";
        auto* cfgNode = fragment.add_nodes();
        cfgNode->set_id(cfgEntryId);
        cfgNode->set_node_type("cfg_entry");
        (*cfgNode->mutable_attributes())["function"] = func.signature;
        (*cfgNode->mutable_attributes())["entry_bb"] = func.entry_bb;

        // Basic block and instruction nodes
        for (const auto& bb : func.blocks) {
            auto* bbNode = fragment.add_nodes();
            bbNode->set_id(bb.id);
            bbNode->set_node_type("basic_block");
            (*bbNode->mutable_attributes())["label"] = bb.label;
            (*bbNode->mutable_attributes())["function"] = func.signature;

            for (const auto& instr : bb.instructions) {
                auto* instrNode = fragment.add_nodes();
                instrNode->set_id(instr.id);
                instrNode->set_node_type("instruction");
                (*instrNode->mutable_attributes())["kind"] = instr.kind;
                (*instrNode->mutable_attributes())["text"] = instr.text;
                if (instr.has_location) {
                    (*instrNode->mutable_attributes())["start_line"] = std::to_string(instr.start.line);
                    (*instrNode->mutable_attributes())["start_column"] = std::to_string(instr.start.column);
                    (*instrNode->mutable_attributes())["start_offset"] = std::to_string(instr.start.offset);
                    (*instrNode->mutable_attributes())["end_line"] = std::to_string(instr.end.line);
                    (*instrNode->mutable_attributes())["end_column"] = std::to_string(instr.end.column);
                    (*instrNode->mutable_attributes())["end_offset"] = std::to_string(instr.end.offset);
                }
            }
        }
    }

    // Edges
    for (const auto& func : state.functions) {
        std::string cfgEntryId = func.signature + "__cfg_entry";

        // function -> cfg_entry (contains)
        auto* e = fragment.add_edges();
        e->set_from(func.signature);
        e->set_to(cfgEntryId);
        e->set_relation("contains");
        e->set_confidence("accurate");

        // function -> parameter (parameter_to)
        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            auto* pe = fragment.add_edges();
            pe->set_from(func.signature);
            pe->set_to(func.signature + "#" + std::to_string(pi) + ":" + func.parameters[pi].second);
            pe->set_relation("parameter_to");
            pe->set_confidence("accurate");
        }

        // CFG edges
        for (const auto& bb : func.blocks) {
            // cfg_entry -> bb (contains)
            auto* cbe = fragment.add_edges();
            cbe->set_from(cfgEntryId);
            cbe->set_to(bb.id);
            cbe->set_relation("contains");
            cbe->set_confidence("accurate");

            for (const auto& instr : bb.instructions) {
                // bb -> instruction (contains)
                auto* ie = fragment.add_edges();
                ie->set_from(bb.id);
                ie->set_to(instr.id);
                ie->set_relation("contains");
                ie->set_confidence("accurate");

                if (instr.kind == "call") {
                    auto* ce = fragment.add_edges();
                    ce->set_from(instr.id);
                    ce->set_to(instr.text);
                    ce->set_relation("calls");
                    ce->set_confidence("may");
                }
            }

            if (bb.terminator_type == "jump") {
                auto* je = fragment.add_edges();
                je->set_from(bb.id);
                je->set_to(bb.terminator_jump_target);
                je->set_relation("control_flow");
                je->set_confidence("accurate");
                (*je->mutable_attributes())["branch"] = "unconditional";
            } else if (bb.terminator_type == "branch") {
                auto* te = fragment.add_edges();
                te->set_from(bb.id);
                te->set_to(bb.terminator_true_bb);
                te->set_relation("control_flow");
                te->set_confidence("accurate");
                (*te->mutable_attributes())["branch"] = "true";
                (*te->mutable_attributes())["condition"] = bb.terminator_condition;

                auto* fe = fragment.add_edges();
                fe->set_from(bb.id);
                fe->set_to(bb.terminator_false_bb);
                fe->set_relation("control_flow");
                fe->set_confidence("accurate");
                (*fe->mutable_attributes())["branch"] = "false";
                (*fe->mutable_attributes())["condition"] = bb.terminator_condition;
            }
        }

        // Method-level calls
        for (const auto& call : func.calls) {
            auto* ce = fragment.add_edges();
            ce->set_from(func.signature);
            ce->set_to(call);
            ce->set_relation("calls");
            ce->set_confidence("may");
        }
    }

    // Use bidirectional streaming to connect, send fragment, and complete
    grpc::ClientContext context;
    // Set a deadline so we don't block indefinitely waiting for server responses.
    // The server processes our messages asynchronously, so we just need to
    // ensure they're sent and then exit promptly.
    auto deadline = std::chrono::system_clock::now() + std::chrono::seconds(2);
    context.set_deadline(deadline);

    auto stream = stub->ConnectWorker(&context);

    // Send WorkerReady
    aunic::WorkerMessage readyMsg;
    readyMsg.set_worker_id("clang-worker-" + std::to_string(getpid()));
    auto* ready = readyMsg.mutable_ready();
    ready->set_engine_version(AUNI_CLANG_WORKER_VERSION);
    ready->set_max_concurrrent_tasks(1);
    stream->Write(readyMsg);

    // Send GraphFragment
    aunic::WorkerMessage fragMsg;
    fragMsg.set_worker_id("clang-worker-" + std::to_string(getpid()));
    fragMsg.mutable_fragment()->CopyFrom(fragment);
    stream->Write(fragMsg);

    // Send TaskCompleted
    aunic::WorkerMessage completedMsg;
    completedMsg.set_worker_id("clang-worker-" + std::to_string(getpid()));
    auto* completed = completedMsg.mutable_completed();
    completed->set_trace_id(fragment.trace_id());
    completed->set_success(true);
    completed->set_simple_text("parsed " + sourceFile);
    stream->Write(completedMsg);

    stream->WritesDone();

    // Drain any server messages until the stream closes or deadline expires
    aunic::OrchestrationMessage response;
    while (stream->Read(&response)) {}

    auto status = stream->Finish();
    if (!status.ok() && status.error_code() != grpc::StatusCode::DEADLINE_EXCEEDED) {
        fprintf(stderr, "gRPC error: %s\n", status.error_message().c_str());
        return false;
    }

    return true;
}

static void outputJson(const ParseState& state, const std::string& outputFile) {
    std::ostringstream ss;
    ss << "{";
    ss << "\"nodes\":[";

    bool firstNode = true;

    for (const auto& func : state.functions) {
        if (!firstNode) ss << ",";
        firstNode = false;
        ss << "{\"id\":\"" << escapeJson(func.signature) << "\"";
        ss << ",\"type\":\"" << (func.is_method ? "method" : "function") << "\"";
        ss << ",\"name\":\"" << escapeJson(func.name) << "\"";
        ss << ",\"return_type\":\"" << escapeJson(func.return_type) << "\"";
        if (func.is_method) {
            ss << ",\"class\":\"" << escapeJson(func.class_name) << "\"";
        }
        ss << ",\"source_file\":\"" << escapeJson(func.source_file) << "\"";
        ss << "}";

        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            ss << ",{\"id\":\"" << escapeJson(func.signature + "#" + std::to_string(pi) + ":" + func.parameters[pi].second) << "\"";
            ss << ",\"type\":\"parameter\"";
            ss << ",\"name\":\"" << escapeJson(func.parameters[pi].first) << "\"";
            ss << "}";
        }

        std::string cfgEntryId = func.signature + "__cfg_entry";
        ss << ",{\"id\":\"" << escapeJson(cfgEntryId) << "\"";
        ss << ",\"type\":\"cfg_entry\"";
        ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
        ss << ",\"entry_bb\":\"" << escapeJson(func.entry_bb) << "\"";
        ss << "}";

        for (const auto& bb : func.blocks) {
            ss << ",{\"id\":\"" << escapeJson(bb.id) << "\"";
            ss << ",\"type\":\"basic_block\"";
            ss << ",\"label\":\"" << escapeJson(bb.label) << "\"";
            ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
            ss << "}";

            for (const auto& instr : bb.instructions) {
                ss << ",{\"id\":\"" << escapeJson(instr.id) << "\"";
                ss << ",\"type\":\"instruction\"";
                ss << ",\"kind\":\"" << escapeJson(instr.kind) << "\"";
                ss << ",\"text\":\"" << escapeJson(instr.text) << "\"";
                if (instr.has_location) {
                    ss << ",\"start_line\":" << instr.start.line;
                    ss << ",\"start_column\":" << instr.start.column;
                    ss << ",\"start_offset\":" << instr.start.offset;
                    ss << ",\"end_line\":" << instr.end.line;
                    ss << ",\"end_column\":" << instr.end.column;
                    ss << ",\"end_offset\":" << instr.end.offset;
                }
                ss << "}";
            }
        }
    }

    ss << "],\"edges\":[";

    bool firstEdge = true;

    for (const auto& func : state.functions) {
        if (!firstEdge) ss << ",";
        firstEdge = false;
        std::string cfgEntryId = func.signature + "__cfg_entry";
        ss << "{\"from\":\"" << escapeJson(func.signature) << "\"";
        ss << ",\"to\":\"" << escapeJson(cfgEntryId) << "\"";
        ss << ",\"relation\":\"contains\"";
        ss << ",\"confidence\":\"accurate\"";
        ss << "}";

        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            if (!firstEdge) ss << ",";
            firstEdge = false;
            ss << "{\"from\":\"" << escapeJson(func.signature) << "\"";
            ss << ",\"to\":\"" << escapeJson(func.signature + "#" + std::to_string(pi) + ":" + func.parameters[pi].second) << "\"";
            ss << ",\"relation\":\"parameter_to\"";
            ss << ",\"confidence\":\"accurate\"";
            ss << "}";
        }

        for (const auto& bb : func.blocks) {
            if (!firstEdge) ss << ",";
            firstEdge = false;
            ss << "{\"from\":\"" << escapeJson(cfgEntryId) << "\"";
            ss << ",\"to\":\"" << escapeJson(bb.id) << "\"";
            ss << ",\"relation\":\"contains\"";
            ss << ",\"confidence\":\"accurate\"";
            ss << "}";

            for (const auto& instr : bb.instructions) {
                if (!firstEdge) ss << ",";
                firstEdge = false;
                ss << "{\"from\":\"" << escapeJson(bb.id) << "\"";
                ss << ",\"to\":\"" << escapeJson(instr.id) << "\"";
                ss << ",\"relation\":\"contains\"";
                ss << ",\"confidence\":\"accurate\"";
                ss << "}";

                if (instr.kind == "call") {
                    if (!firstEdge) ss << ",";
                    firstEdge = false;
                    ss << "{\"from\":\"" << escapeJson(instr.id) << "\"";
                    ss << ",\"to\":\"" << escapeJson(instr.text) << "\"";
                    ss << ",\"relation\":\"calls\"";
                    ss << ",\"confidence\":\"may\"";
                    ss << "}";
                }
            }

            if (bb.terminator_type == "jump") {
                if (!firstEdge) ss << ",";
                firstEdge = false;
                ss << "{\"from\":\"" << escapeJson(bb.id) << "\"";
                ss << ",\"to\":\"" << escapeJson(bb.terminator_jump_target) << "\"";
                ss << ",\"relation\":\"control_flow\"";
                ss << ",\"confidence\":\"accurate\"";
                ss << ",\"branch\":\"unconditional\"";
                ss << "}";
            } else if (bb.terminator_type == "branch") {
                if (!firstEdge) ss << ",";
                firstEdge = false;
                ss << "{\"from\":\"" << escapeJson(bb.id) << "\"";
                ss << ",\"to\":\"" << escapeJson(bb.terminator_true_bb) << "\"";
                ss << ",\"relation\":\"control_flow\"";
                ss << ",\"confidence\":\"accurate\"";
                ss << ",\"branch\":\"true\"";
                ss << ",\"condition\":\"" << escapeJson(bb.terminator_condition) << "\"";
                ss << "}";

                if (!firstEdge) ss << ",";
                firstEdge = false;
                ss << "{\"from\":\"" << escapeJson(bb.id) << "\"";
                ss << ",\"to\":\"" << escapeJson(bb.terminator_false_bb) << "\"";
                ss << ",\"relation\":\"control_flow\"";
                ss << ",\"confidence\":\"accurate\"";
                ss << ",\"branch\":\"false\"";
                ss << ",\"condition\":\"" << escapeJson(bb.terminator_condition) << "\"";
                ss << "}";
            }
        }

        for (const auto& call : func.calls) {
            if (!firstEdge) ss << ",";
            firstEdge = false;
            ss << "{\"from\":\"" << escapeJson(func.signature) << "\"";
            ss << ",\"to\":\"" << escapeJson(call) << "\"";
            ss << ",\"relation\":\"calls\"";
            ss << ",\"confidence\":\"may\"";
            ss << "}";
        }
    }

    ss << "]}";

    if (outputFile.empty()) {
        printf("%s\n", ss.str().c_str());
    } else {
        std::ofstream ofs(outputFile);
        if (ofs.is_open()) {
            ofs << ss.str() << std::endl;
        } else {
            fprintf(stderr, "ERROR: Cannot open output file %s\n", outputFile.c_str());
            return;
        }
    }
}

int main(int argc, const char** argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: auni-clang-worker [options] <source_file>\n");
        fprintf(stderr, "Options:\n");
        fprintf(stderr, "  --version          Print version info as JSON and exit\n");
        fprintf(stderr, "  -o <file>          Output JSON file (default: stdout)\n");
        fprintf(stderr, "  -I <dir>           Add include directory\n");
        fprintf(stderr, "  -D <macro>         Add preprocessor define\n");
        fprintf(stderr, "  --grpc-port=<port> Send results via gRPC instead of stdout\n");
        return 1;
    }

    std::string firstArg = argv[1];
    if (firstArg == "--version") {
        CXString libclangVer = clang_getClangVersion();
        printf("{\"worker_version\":\"%s\",\"libclang_version\":\"%s\"}\n",
               AUNI_CLANG_WORKER_VERSION, clang_getCString(libclangVer));
        clang_disposeString(libclangVer);
        return 0;
    }

    std::string outputFile;
    std::vector<std::string> includeDirs;
    std::vector<std::string> defines;
    std::string sourceFile;
    int grpcPort = 0;

    for (int i = 1; i < argc; ++i) {
        std::string arg = argv[i];
        if (arg == "-o" && i + 1 < argc) {
            outputFile = argv[++i];
        } else if (arg == "-I" && i + 1 < argc) {
            includeDirs.push_back(argv[++i]);
        } else if (arg == "-D" && i + 1 < argc) {
            defines.push_back(argv[++i]);
        } else if (arg.rfind("--grpc-port=", 0) == 0) {
            grpcPort = std::stoi(arg.substr(std::string("--grpc-port=").length()));
        } else if (arg[0] != '-') {
            sourceFile = arg;
        }
    }

    if (sourceFile.empty()) {
        fprintf(stderr, "ERROR: No source file specified\n");
        return 1;
    }

    std::vector<const char*> args;
    args.push_back("-x");
    args.push_back("c++");
    for (auto& d : defines) {
        args.push_back("-D");
        args.push_back(d.c_str());
    }
    for (auto& inc : includeDirs) {
        args.push_back("-I");
        args.push_back(inc.c_str());
    }

    CXIndex index = clang_createIndex(0, 0);

    CXTranslationUnit tu = nullptr;
    CXErrorCode err = clang_parseTranslationUnit2(
        index,
        sourceFile.c_str(),
        args.data(), args.size(),
        nullptr, 0,
        CXTranslationUnit_DetailedPreprocessingRecord,
        &tu
    );

    if (err != CXError_Success || !tu) {
        fprintf(stderr, "ERROR: Failed to parse %s (error code %d)\n", sourceFile.c_str(), err);
        clang_disposeIndex(index);
        return 1;
    }

    unsigned numDiags = clang_getNumDiagnostics(tu);
    for (unsigned i = 0; i < numDiags; ++i) {
        CXDiagnostic diag = clang_getDiagnostic(tu, i);
        CXDiagnosticSeverity severity = clang_getDiagnosticSeverity(diag);
        if (severity >= CXDiagnostic_Error) {
            CXString msg = clang_getDiagnosticSpelling(diag);
            fprintf(stderr, "DIAG: %s\n", clang_getCString(msg));
            clang_disposeString(msg);
        }
        clang_disposeDiagnostic(diag);
    }

    ParseState state;
    state.main_file = sourceFile;

    CXCursor rootCursor = clang_getTranslationUnitCursor(tu);
    clang_visitChildren(rootCursor, visitTopLevel, &state);

    if (grpcPort > 0) {
        if (!sendViaGrpc(state, grpcPort, sourceFile)) {
            clang_disposeTranslationUnit(tu);
            clang_disposeIndex(index);
            return 1;
        }
    } else {
        outputJson(state, outputFile);
    }

    clang_disposeTranslationUnit(tu);
    clang_disposeIndex(index);

    return 0;
}
