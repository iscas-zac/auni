#ifndef CFG_UTILS_H
#define CFG_UTILS_H

#include "cfg_data.h"
#include "clang-c/Index.h"

std::string escapeJson(const std::string& s);
std::string getCursorSpelling(CXCursor cursor);
std::string getTypeSpelling(CXType type);
std::string getCursorKindSpelling(CXCursorKind kind);
std::string getFileFromLocation(CXSourceLocation loc);
bool isInMainFile(CXSourceLocation loc, const std::string& mainFile);
std::string cursorText(CXCursor cursor);
bool isSimpleIdentifier(const std::string& s);
std::string getCallTargetName(CXCursor callExpr);

#endif
