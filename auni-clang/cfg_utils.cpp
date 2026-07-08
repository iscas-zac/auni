#include "cfg_utils.h"

std::string escapeJson(const std::string& s) {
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

std::string getCursorSpelling(CXCursor cursor) {
    CXString str = clang_getCursorSpelling(cursor);
    std::string result(clang_getCString(str));
    clang_disposeString(str);
    return result;
}

std::string getTypeSpelling(CXType type) {
    CXString str = clang_getTypeSpelling(type);
    std::string result(clang_getCString(str));
    clang_disposeString(str);
    return result;
}

std::string getCursorKindSpelling(CXCursorKind kind) {
    CXString str = clang_getCursorKindSpelling(kind);
    std::string result(clang_getCString(str));
    clang_disposeString(str);
    return result;
}

std::string getFileFromLocation(CXSourceLocation loc) {
    CXFile file;
    unsigned line, col, offset;
    clang_getExpansionLocation(loc, &file, &line, &col, &offset);
    if (!file) return "";
    CXString fileName = clang_getFileName(file);
    std::string result(clang_getCString(fileName));
    clang_disposeString(fileName);
    char* absPath = realpath(result.c_str(), nullptr);
    if (absPath) {
        result = std::string(absPath);
        free(absPath);
    }
    return result;
}

bool isInMainFile(CXSourceLocation loc, const std::string& mainFile) {
    std::string file = getFileFromLocation(loc);
    if (file.empty()) return false;
    std::string absMainFile = mainFile;
    char* absPath = realpath(mainFile.c_str(), nullptr);
    if (absPath) {
        absMainFile = std::string(absPath);
        free(absPath);
    }
    return file == absMainFile || file.find(absMainFile) != std::string::npos;
}

std::string cursorText(CXCursor cursor) {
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

bool isSimpleIdentifier(const std::string& s) {
    if (s.empty()) return false;
    if (!(std::isalpha(static_cast<unsigned char>(s[0])) || s[0] == '_')) return false;
    for (size_t i = 1; i < s.size(); ++i) {
        if (!(std::isalnum(static_cast<unsigned char>(s[i])) || s[i] == '_')) return false;
    }
    return true;
}

std::string getCallTargetName(CXCursor callExpr) {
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
    std::string bareName = getCursorSpelling(callExpr);
    int argCount = 0;
    clang_visitChildren(callExpr, [](CXCursor, CXCursor, CXClientData d) -> CXChildVisitResult {
        ++*static_cast<int*>(d);
        return CXChildVisit_Continue;
    }, &argCount);
    if (argCount > 0) argCount -= 1;
    std::string fallback = bareName + "(";
    for (int i = 0; i < argCount; ++i) {
        if (i > 0) fallback += ",";
        fallback += "?";
    }
    fallback += ")";
    return fallback;
}
