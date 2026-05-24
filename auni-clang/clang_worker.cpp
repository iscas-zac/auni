#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>
#include <set>
#include <map>
#include <fstream>
#include <sstream>

#include "clang-c/Index.h"

#define AUNI_CLANG_WORKER_VERSION "0.2.0"

struct FuncInfo {
    std::string name;
    std::string signature;
    std::string return_type;
    std::vector<std::pair<std::string, std::string>> parameters;
    std::vector<std::string> calls;
    std::string source_file;
    bool is_method;
    std::string class_name;
};

struct ParseState {
    std::string main_file;
    std::vector<FuncInfo> functions;
    std::string current_func;
    std::map<std::string, std::vector<std::string>> func_calls;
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

static CXChildVisitResult visitForCalls(CXCursor cursor, CXCursor parent, CXClientData data) {
    auto* calls = static_cast<std::vector<std::string>*>(data);
    CXCursorKind kind = clang_getCursorKind(cursor);

    if (kind == CXCursor_CallExpr) {
        CXCursor referenced = clang_getCursorReferenced(cursor);
        if (clang_isInvalid(referenced.kind) == 0) {
            std::string calleeName = getCursorSpelling(referenced);
            if (!calleeName.empty()) {
                CXCursorKind refKind = clang_getCursorKind(referenced);
                if (refKind == CXCursor_CXXMethod || refKind == CXCursor_Constructor || refKind == CXCursor_Destructor) {
                    CXCursor parentClass = clang_getCursorSemanticParent(referenced);
                    std::string className = getCursorSpelling(parentClass);
                    if (!className.empty()) {
                        calleeName = className + "::" + calleeName;
                    }
                }
                calls->push_back(calleeName);
            }
        }
    }

    clang_visitChildren(cursor, visitForCalls, data);
    return CXChildVisit_Continue;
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

        FuncInfo info;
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

        std::vector<std::string> calls;
        clang_visitChildren(cursor, visitForCalls, &calls);
        info.calls = calls;

        state->functions.push_back(std::move(info));
    }

    if (kind == CXCursor_Namespace || kind == CXCursor_ClassDecl || kind == CXCursor_StructDecl) {
        clang_visitChildren(cursor, visitTopLevel, data);
    }

    return CXChildVisit_Continue;
}

int main(int argc, const char** argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: auni-clang-worker [options] <source_file>\n");
        fprintf(stderr, "Options:\n");
        fprintf(stderr, "  --version    Print version info as JSON and exit\n");
        fprintf(stderr, "  -o <file>    Output JSON file (default: stdout)\n");
        fprintf(stderr, "  -I <dir>     Add include directory\n");
        fprintf(stderr, "  -D <macro>   Add preprocessor define\n");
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

    for (int i = 1; i < argc; ++i) {
        std::string arg = argv[i];
        if (arg == "-o" && i + 1 < argc) {
            outputFile = argv[++i];
        } else if (arg == "-I" && i + 1 < argc) {
            includeDirs.push_back(argv[++i]);
        } else if (arg == "-D" && i + 1 < argc) {
            defines.push_back(argv[++i]);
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

    std::ostringstream ss;
    ss << "{";
    ss << "\"nodes\":[";
    for (size_t fi = 0; fi < state.functions.size(); ++fi) {
        auto& func = state.functions[fi];
        if (fi > 0) ss << ",";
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
    }
    ss << "],\"edges\":[";
    bool firstEdge = true;
    for (auto& func : state.functions) {
        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            if (!firstEdge) ss << ",";
            firstEdge = false;
            ss << "{\"from\":\"" << escapeJson(func.signature) << "\"";
            ss << ",\"to\":\"" << escapeJson(func.signature + "#" + std::to_string(pi) + ":" + func.parameters[pi].second) << "\"";
            ss << ",\"relation\":\"parameter_to\"";
            ss << ",\"confidence\":\"accurate\"";
            ss << "}";
        }
        for (auto& call : func.calls) {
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

    clang_disposeTranslationUnit(tu);
    clang_disposeIndex(index);

    if (outputFile.empty()) {
        printf("%s\n", ss.str().c_str());
    } else {
        std::ofstream ofs(outputFile);
        if (ofs.is_open()) {
            ofs << ss.str() << std::endl;
        } else {
            fprintf(stderr, "ERROR: Cannot open output file %s\n", outputFile.c_str());
            return 1;
        }
    }

    return 0;
}
