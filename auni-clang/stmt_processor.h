#ifndef STMT_PROCESSOR_H
#define STMT_PROCESSOR_H

#include "cfg_data.h"
#include "cfg_builder.h"

extern FunctionCfgInfo* g_currentFuncInfo;

CXCursor getChildByKind(CXCursor parent, CXCursorKind targetKind, int skipCount = 0);
CXCursor getIfCondition(CXCursor ifStmt);
CXCursor getIfThenBody(CXCursor ifStmt);
CXCursor getIfElseBody(CXCursor ifStmt);
CXCursor getWhileCondition(CXCursor whileStmt);
CXCursor getWhileBody(CXCursor whileStmt);
CXCursor getForBody(CXCursor forStmt);
CXCursor getForCondition(CXCursor forStmt);
CXCursor getForInit(CXCursor forStmt);
CXCursor getForIncrement(CXCursor forStmt);

std::vector<std::pair<std::string, CXSourceRange>> extractNestedCalls(CXCursor cursor);
std::vector<std::string> extractCallArgs(CXCursor callExpr);
std::vector<std::string> extractVarRefs(CXCursor expr);

void buildCfgForCompoundStmt(CXCursor compound, CfgBuilder& builder);
void buildCfgForDeclStmt(CXCursor declStmt, CfgBuilder& builder, FunctionCfgInfo* funcInfo);
void buildCfgForCallExpr(CXCursor callExpr, CfgBuilder& builder);
void buildCfgForExprStmt(CXCursor exprStmt, CfgBuilder& builder);
void buildCfgForReturnStmt(CXCursor returnStmt, CfgBuilder& builder);
void buildCfgForIfStmt(CXCursor ifStmt, CfgBuilder& builder);
void buildCfgForWhileStmt(CXCursor whileStmt, CfgBuilder& builder);
void buildCfgForDoStmt(CXCursor doStmt, CfgBuilder& builder);
void buildCfgForForStmt(CXCursor forStmt, CfgBuilder& builder);
void buildCfgForStmt(CXCursor stmt, CfgBuilder& builder);
void buildCfgForFunction(CXCursor funcDecl, FunctionCfgInfo& cfgInfo);

#endif
