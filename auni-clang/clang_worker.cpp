#include "cfg_data.h"
#include "cfg_builder.h"
#include "cfg_utils.h"
#include "stmt_processor.h"

#include "generated/aunic.grpc.pb.h"
#include <grpcpp/grpcpp.h>

std::unordered_map<size_t, size_t> g_newInstrForAssign;

namespace absl {
ABSL_NAMESPACE_BEGIN
void Mutex::Dtor() {}
ABSL_NAMESPACE_END
}

#define AUNI_CLANG_WORKER_VERSION "0.3.0"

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

        CXSourceRange range = clang_getCursorExtent(cursor);
        CXSourceLocation rangeStart = clang_getRangeStart(range);
        CXSourceLocation rangeEnd = clang_getRangeEnd(range);
        unsigned startLine, startCol, offset;
        unsigned endLine, endCol, endOffset;
        CXFile startFile, endFile;
        clang_getExpansionLocation(rangeStart, &startFile, &startLine, &startCol, &offset);
        clang_getExpansionLocation(rangeEnd, &endFile, &endLine, &endCol, &endOffset);
        if (startLine > 0) {
            info.start_line = startLine - 1;
            info.start_column = startCol - 1;
        }
        if (endLine > 0) {
            info.end_line = endLine - 1;
            info.end_column = endCol - 1;
        }

        CXSourceLocation spellingLoc = clang_getCursorLocation(cursor);
        unsigned nameLine, nameCol, nameEndLine, nameEndCol;
        clang_getSpellingLocation(spellingLoc, &startFile, &nameLine, &nameCol, &offset);
        if (nameLine > 0 && nameCol > 0) {
            info.name_start_line = nameLine - 1;
            info.name_start_column = nameCol - 1;
            size_t nameLen = info.name.size();
            info.name_end_line = info.name_start_line;
            info.name_end_column = info.name_start_column + nameLen;
        }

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

            std::array<int, 4> span = {-1, -1, -1, -1};
            CXSourceLocation argLoc = clang_getCursorLocation(argCursor);
            CXFile argFile;
            unsigned argLine, argCol, argOffset;
            clang_getSpellingLocation(argLoc, &argFile, &argLine, &argCol, &argOffset);
            if (argLine > 0 && argCol > 0) {
                span[0] = argLine - 1;
                span[1] = argCol - 1;
                span[2] = span[0];
                span[3] = span[1] + argName.size();
            }
            info.parameter_spans.push_back(span);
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

static bool sendViaGrpc(const ParseState& state, int grpcPort, const std::string& sourceFile) {
    std::string target = "127.0.0.1:" + std::to_string(grpcPort);
    auto channel = grpc::CreateChannel(target, grpc::InsecureChannelCredentials());
    auto stub = aunic::AnalysisOrchestrator::NewStub(channel);

    aunic::GraphFragment fragment;
    fragment.set_trace_id("clang-" + sourceFile);

    size_t nextGlobalId = 0;
    std::map<std::string, size_t> funcSignatureToId;
    std::map<std::string, size_t> externalCallTargetToId;
    std::map<size_t, size_t> bbIdToGlobalId;
    std::map<size_t, size_t> instrIdToGlobalId;

    for (const auto& func : state.functions) {
        size_t funcId = nextGlobalId++;
        funcSignatureToId[func.signature] = funcId;
        auto* node = fragment.add_nodes();
        node->set_id(funcId);
        node->set_node_type(func.is_method ? "method" : "function");
        (*node->mutable_attributes())["name"] = func.name;
        (*node->mutable_attributes())["return_type"] = func.return_type;
        if (func.is_method) {
            (*node->mutable_attributes())["class"] = func.class_name;
        }
        (*node->mutable_attributes())["source"] = func.source_file;
        if (func.start_line >= 0) {
            (*node->mutable_attributes())["start_line"] = std::to_string(func.start_line);
            (*node->mutable_attributes())["start_column"] = std::to_string(func.start_column);
        }
        if (func.end_line >= 0) {
            (*node->mutable_attributes())["end_line"] = std::to_string(func.end_line);
            (*node->mutable_attributes())["end_column"] = std::to_string(func.end_column);
        }
        if (func.name_start_line >= 0) {
            (*node->mutable_attributes())["name_start_line"] = std::to_string(func.name_start_line);
            (*node->mutable_attributes())["name_start_column"] = std::to_string(func.name_start_column);
            (*node->mutable_attributes())["name_end_line"] = std::to_string(func.name_end_line);
            (*node->mutable_attributes())["name_end_column"] = std::to_string(func.name_end_column);
        }

        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            auto* pNode = fragment.add_nodes();
            size_t paramId = nextGlobalId++;
            pNode->set_id(paramId);
            pNode->set_node_type("parameter");
            (*pNode->mutable_attributes())["name"] = func.parameters[pi].first;
            (*pNode->mutable_attributes())["function"] = func.signature;
            (*pNode->mutable_attributes())["index"] = std::to_string(pi);
            if (pi < func.parameter_spans.size() && func.parameter_spans[pi][0] >= 0) {
                const auto& span = func.parameter_spans[pi];
                (*pNode->mutable_attributes())["source"] = func.source_file;
                (*pNode->mutable_attributes())["name_start_line"] = std::to_string(span[0]);
                (*pNode->mutable_attributes())["name_start_column"] = std::to_string(span[1]);
                (*pNode->mutable_attributes())["name_end_line"] = std::to_string(span[2]);
                (*pNode->mutable_attributes())["name_end_column"] = std::to_string(span[3]);
            }
        }

        size_t cfgEntryId = nextGlobalId++;
        auto* cfgNode = fragment.add_nodes();
        cfgNode->set_id(cfgEntryId);
        cfgNode->set_node_type("cfg_entry");
        (*cfgNode->mutable_attributes())["function"] = func.signature;
        (*cfgNode->mutable_attributes())["entry_bb"] = std::to_string(func.entry_bb);

        for (const auto& bb : func.blocks) {
            size_t bbGlobalId = nextGlobalId++;
            bbIdToGlobalId[bb.id] = bbGlobalId;
            auto* bbNode = fragment.add_nodes();
            bbNode->set_id(bbGlobalId);
            bbNode->set_node_type("basic_block");
            (*bbNode->mutable_attributes())["label"] = bb.label;
            (*bbNode->mutable_attributes())["function"] = func.signature;

            for (const auto& instr : bb.instructions) {
                size_t instrGlobalId = nextGlobalId++;
                instrIdToGlobalId[instr.id] = instrGlobalId;
                auto* instrNode = fragment.add_nodes();
                instrNode->set_id(instrGlobalId);
                instrNode->set_node_type("instruction");
                (*instrNode->mutable_attributes())["kind"] = instr.kind;
                (*instrNode->mutable_attributes())["text"] = instr.text;
                (*instrNode->mutable_attributes())["function"] = func.signature;
                if (instr.has_location) {
                    (*instrNode->mutable_attributes())["start_line"] = std::to_string(instr.start.line);
                    (*instrNode->mutable_attributes())["start_column"] = std::to_string(instr.start.column);
                    (*instrNode->mutable_attributes())["end_line"] = std::to_string(instr.end.line);
                    (*instrNode->mutable_attributes())["end_column"] = std::to_string(instr.end.column);
                }
                if (!instr.call_target.empty()) {
                    (*instrNode->mutable_attributes())["call_target"] = instr.call_target;
                }
                if (!instr.new_type.empty()) {
                    (*instrNode->mutable_attributes())["new_type"] = instr.new_type;
                }
                if (!instr.assigned_var.empty()) {
                    (*instrNode->mutable_attributes())["assigned_var"] = instr.assigned_var;
                }
            }
        }

        for (const auto& var : func.local_vars) {
            auto* varNode = fragment.add_nodes();
            size_t varId = nextGlobalId++;
            varNode->set_id(varId);
            varNode->set_node_type("variable");
            (*varNode->mutable_attributes())["name"] = var.name;
            (*varNode->mutable_attributes())["type"] = var.type;
            (*varNode->mutable_attributes())["function"] = func.signature;
            if (var.start_line >= 0) {
                (*varNode->mutable_attributes())["start_line"] = std::to_string(var.start_line);
                (*varNode->mutable_attributes())["start_column"] = std::to_string(var.start_column);
                (*varNode->mutable_attributes())["end_line"] = std::to_string(var.end_line);
                (*varNode->mutable_attributes())["end_column"] = std::to_string(var.end_column);
            }
        }

        for (const auto& heap : func.heap_objects) {
            auto* heapNode = fragment.add_nodes();
            size_t heapId = nextGlobalId++;
            heapNode->set_id(heapId);
            heapNode->set_node_type("heap_object");
            (*heapNode->mutable_attributes())["type"] = heap[1];
            (*heapNode->mutable_attributes())["function"] = func.signature;
            if (heap[2] != "-1") {
                (*heapNode->mutable_attributes())["line"] = heap[2];
                (*heapNode->mutable_attributes())["column"] = heap[3];
            }
        }
    }

    nextGlobalId = 0;

    for (const auto& func : state.functions) {
        size_t funcId = funcSignatureToId[func.signature];
        size_t cfgEntryId = nextGlobalId++;

        auto* edge = fragment.add_edges();
        edge->set_from(funcId);
        edge->set_to(cfgEntryId);
        edge->set_relation("contains");
        edge->set_confidence("accurate");

        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            size_t paramId = nextGlobalId++;
            auto* e = fragment.add_edges();
            e->set_from(funcId);
            e->set_to(paramId);
            e->set_relation("parameter_to");
            e->set_confidence("accurate");
        }

        for (const auto& var : func.local_vars) {
            size_t varId = nextGlobalId++;
            if (var.defining_instr_id != 0) {
                auto* e = fragment.add_edges();
                e->set_from(varId);
                auto instrIt = instrIdToGlobalId.find(var.defining_instr_id);
                if (instrIt != instrIdToGlobalId.end()) {
                    e->set_to(instrIt->second);
                } else {
                    e->set_to(var.defining_instr_id);
                }
                e->set_relation("defined_at");
                e->set_confidence("accurate");
            }
        }

        std::set<std::string> knownVars;
        for (const auto& var : func.local_vars) knownVars.insert(var.name);
        for (const auto& param : func.parameters) knownVars.insert(param.first);

        for (const auto& bb : func.blocks) {
            size_t bbGlobalId = bbIdToGlobalId[bb.id];
            auto* e = fragment.add_edges();
            e->set_from(cfgEntryId);
            e->set_to(bbGlobalId);
            e->set_relation("contains");
            e->set_confidence("accurate");

            for (size_t idx = 0; idx < bb.instructions.size(); ++idx) {
                const auto& instr = bb.instructions[idx];
                size_t instrGlobalId = instrIdToGlobalId[instr.id];

                auto* e2 = fragment.add_edges();
                e2->set_from(bbGlobalId);
                e2->set_to(instrGlobalId);
                e2->set_relation("contains");
                e2->set_confidence("accurate");

                if (instr.kind == "call" && !instr.call_target.empty()) {
                    size_t targetId = 0;
                    auto it = funcSignatureToId.find(instr.call_target);
                    if (it != funcSignatureToId.end()) {
                        targetId = it->second;
                    } else {
                        auto extIt = externalCallTargetToId.find(instr.call_target);
                        if (extIt != externalCallTargetToId.end()) {
                            targetId = extIt->second;
                        } else {
                            targetId = nextGlobalId++;
                            externalCallTargetToId[instr.call_target] = targetId;
                            auto* extNode = fragment.add_nodes();
                            extNode->set_id(targetId);
                            extNode->set_node_type("function");
                            (*extNode->mutable_attributes())["name"] = instr.call_target;
                            (*extNode->mutable_attributes())["accuracy"] = "may";
                        }
                    }
                    auto* e3 = fragment.add_edges();
                    e3->set_from(instrGlobalId);
                    e3->set_to(targetId);
                    e3->set_relation("calls");
                    e3->set_confidence("may");

                    for (size_t ai = 0; ai < instr.call_args.size(); ++ai) {
                        std::string argText = instr.call_args[ai];
                        size_t s = argText.find_first_not_of(" \t\n\r");
                        size_t e = argText.find_last_not_of(" \t\n\r");
                        if (s == std::string::npos) continue;
                        argText = argText.substr(s, e - s + 1);
                        if (isSimpleIdentifier(argText)) {
                            auto* e4 = fragment.add_edges();
                            e4->set_from(instrGlobalId);
                            e4->set_to(targetId);
                            e4->set_relation("argument_to");
                            e4->set_confidence("may");
                            (*e4->mutable_attributes())["arg_index"] = std::to_string(ai);
                            (*e4->mutable_attributes())["arg_name"] = argText;
                        }
                    }
                }

                if (instr.kind == "new" && !instr.new_type.empty()) {
                    auto* e3 = fragment.add_edges();
                    e3->set_from(instrGlobalId);
                    e3->set_to(instrGlobalId);
                    e3->set_relation("points_to");
                    e3->set_confidence("accurate");
                }

                if (instr.kind == "assign" && !instr.assigned_var.empty()) {
                    auto* e3 = fragment.add_edges();
                    e3->set_from(instrGlobalId);
                    e3->set_to(instrGlobalId);
                    e3->set_relation("assigns");
                    e3->set_confidence("accurate");

                    if (instr.text.find('(') != std::string::npos &&
                        instr.text.find(')') != std::string::npos) {
                        for (size_t pi = idx; pi > 0; pi--) {
                            const auto& prev = bb.instructions[pi - 1];
                            if (prev.kind == "call" && !prev.call_target.empty()) {
                                size_t returnFromId = 0;
                                auto it = funcSignatureToId.find(prev.call_target);
                                if (it != funcSignatureToId.end()) {
                                    returnFromId = it->second;
                                } else {
                                    auto extIt = externalCallTargetToId.find(prev.call_target);
                                    if (extIt != externalCallTargetToId.end()) {
                                        returnFromId = extIt->second;
                                    } else {
                                        returnFromId = nextGlobalId++;
                                        externalCallTargetToId[prev.call_target] = returnFromId;
                                        auto* extNode = fragment.add_nodes();
                                        extNode->set_id(returnFromId);
                                        extNode->set_node_type("function");
                                        (*extNode->mutable_attributes())["name"] = prev.call_target;
                                        (*extNode->mutable_attributes())["accuracy"] = "may";
                                    }
                                }
                                auto* e4 = fragment.add_edges();
                                e4->set_from(returnFromId);
                                e4->set_to(instrGlobalId);
                                e4->set_relation("returns_to");
                                e4->set_confidence("may");
                                break;
                            }
                        }
                    }

                    auto it = g_newInstrForAssign.find(instr.id);
                    if (it != g_newInstrForAssign.end()) {
                        auto newInstrIt = instrIdToGlobalId.find(it->second);
                        size_t newInstrGlobalId = newInstrIt != instrIdToGlobalId.end() ? newInstrIt->second : it->second;
                        auto* e4 = fragment.add_edges();
                        e4->set_from(instrGlobalId);
                        e4->set_to(newInstrGlobalId);
                        e4->set_relation("bridge");
                        e4->set_confidence("accurate");
                    }
                }

                {
                    std::set<std::string> seen;
                    for (const auto& usedName : instr.used_vars) {
                        if (knownVars.count(usedName) && seen.insert(usedName).second) {
                            auto* e3 = fragment.add_edges();
                            e3->set_from(instrGlobalId);
                            e3->set_to(instrGlobalId);
                            e3->set_relation("use");
                            e3->set_confidence("accurate");
                            (*e3->mutable_attributes())["var_name"] = usedName;
                        }
                    }
                }
            }

            if (bb.terminator_type == "jump") {
                auto* e = fragment.add_edges();
                e->set_from(bbGlobalId);
                size_t jumpTargetGlobalId = bbIdToGlobalId[bb.terminator_jump_target];
                e->set_to(jumpTargetGlobalId);
                e->set_relation("control_flow");
                e->set_confidence("accurate");
                (*e->mutable_attributes())["branch"] = "unconditional";
            } else if (bb.terminator_type == "branch") {
                auto* e = fragment.add_edges();
                e->set_from(bbGlobalId);
                size_t trueTargetGlobalId = bbIdToGlobalId[bb.terminator_true_bb];
                e->set_to(trueTargetGlobalId);
                e->set_relation("control_flow");
                e->set_confidence("accurate");
                (*e->mutable_attributes())["branch"] = "true";
                (*e->mutable_attributes())["condition"] = bb.terminator_condition;

                auto* e2 = fragment.add_edges();
                e2->set_from(bbGlobalId);
                size_t falseTargetGlobalId = bbIdToGlobalId[bb.terminator_false_bb];
                e2->set_to(falseTargetGlobalId);
                e2->set_relation("control_flow");
                e2->set_confidence("accurate");
                (*e2->mutable_attributes())["branch"] = "false";
                (*e2->mutable_attributes())["condition"] = bb.terminator_condition;
            }
        }

        for (const auto& call : func.calls) {
            auto* e = fragment.add_edges();
            e->set_from(funcId);
            size_t callToId = 0;
            auto it = funcSignatureToId.find(call);
            if (it != funcSignatureToId.end()) {
                callToId = it->second;
            } else {
                auto extIt = externalCallTargetToId.find(call);
                if (extIt != externalCallTargetToId.end()) {
                    callToId = extIt->second;
                } else {
                    callToId = nextGlobalId++;
                    externalCallTargetToId[call] = callToId;
                    auto* extNode = fragment.add_nodes();
                    extNode->set_id(callToId);
                    extNode->set_node_type("function");
                    (*extNode->mutable_attributes())["name"] = call;
                    (*extNode->mutable_attributes())["accuracy"] = "may";
                }
            }
            e->set_to(callToId);
            e->set_relation("calls");
            e->set_confidence("may");
        }
    }

    std::chrono::system_clock::time_point deadline =
        std::chrono::system_clock::now() + std::chrono::seconds(2);

    grpc::ClientContext context;
    context.set_deadline(deadline);
    auto stream = stub->ConnectWorker(&context);

    aunic::WorkerMessage msg;
    msg.set_worker_id("clang-worker");
    msg.mutable_fragment()->CopyFrom(fragment);
    stream->Write(msg);

    stream->WritesDone();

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
    size_t nextGlobalId = 0;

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
        if (func.start_line >= 0) {
            ss << ",\"start_line\":" << func.start_line;
            ss << ",\"start_column\":" << func.start_column;
        }
        if (func.end_line >= 0) {
            ss << ",\"end_line\":" << func.end_line;
            ss << ",\"end_column\":" << func.end_column;
        }
        if (func.name_start_line >= 0) {
            ss << ",\"name_start_line\":" << func.name_start_line;
            ss << ",\"name_start_column\":" << func.name_start_column;
            ss << ",\"name_end_line\":" << func.name_end_line;
            ss << ",\"name_end_column\":" << func.name_end_column;
        }
        ss << "}";

        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            size_t paramId = nextGlobalId++;
            ss << ",{\"id\":\"" << std::to_string(paramId) << "\"";
            ss << ",\"type\":\"parameter\"";
            ss << ",\"name\":\"" << escapeJson(func.parameters[pi].first) << "\"";
            ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
            if (pi < func.parameter_spans.size() && func.parameter_spans[pi][0] >= 0) {
                const auto& span = func.parameter_spans[pi];
                ss << ",\"source\":\"" << escapeJson(func.source_file) << "\"";
                ss << ",\"name_start_line\":" << span[0];
                ss << ",\"name_start_column\":" << span[1];
                ss << ",\"name_end_line\":" << span[2];
                ss << ",\"name_end_column\":" << span[3];
            }
            ss << "}";
        }

        size_t cfgEntryId = nextGlobalId++;
        ss << ",{\"id\":\"" << std::to_string(cfgEntryId) << "\"";
        ss << ",\"type\":\"cfg_entry\"";
        ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
        ss << ",\"entry_bb\":\"" << std::to_string(func.entry_bb) << "\"";
        ss << "}";

        for (const auto& bb : func.blocks) {
            ss << ",{\"id\":\"" << std::to_string(bb.id) << "\"";
            ss << ",\"type\":\"basic_block\"";
            ss << ",\"label\":\"" << escapeJson(bb.label) << "\"";
            ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
            ss << "}";

            for (const auto& instr : bb.instructions) {
                ss << ",{\"id\":\"" << std::to_string(instr.id) << "\"";
                ss << ",\"type\":\"instruction\"";
                ss << ",\"kind\":\"" << escapeJson(instr.kind) << "\"";
                ss << ",\"text\":\"" << escapeJson(instr.text) << "\"";
                ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
                if (instr.has_location) {
                    ss << ",\"start_line\":" << instr.start.line;
                    ss << ",\"start_column\":" << instr.start.column;
                    ss << ",\"start_offset\":" << instr.start.offset;
                    ss << ",\"end_line\":" << instr.end.line;
                    ss << ",\"end_column\":" << instr.end.column;
                    ss << ",\"end_offset\":" << instr.end.offset;
                }
                if (!instr.call_target.empty()) {
                    ss << ",\"call_target\":\"" << escapeJson(instr.call_target) << "\"";
                }
                if (!instr.new_type.empty()) {
                    ss << ",\"new_type\":\"" << escapeJson(instr.new_type) << "\"";
                }
                if (!instr.assigned_var.empty()) {
                    ss << ",\"assigned_var\":\"" << escapeJson(instr.assigned_var) << "\"";
                }
                ss << "}";
            }
        }

        for (const auto& var : func.local_vars) {
            size_t varId = nextGlobalId++;
            ss << ",{\"id\":\"" << std::to_string(varId) << "\"";
            ss << ",\"type\":\"variable\"";
            ss << ",\"name\":\"" << escapeJson(var.name) << "\"";
            ss << ",\"var_type\":\"" << escapeJson(var.type) << "\"";
            ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
            if (var.start_line >= 0) {
                ss << ",\"start_line\":" << var.start_line;
                ss << ",\"start_column\":" << var.start_column;
                ss << ",\"end_line\":" << var.end_line;
                ss << ",\"end_column\":" << var.end_column;
            }
            ss << "}";
        }

        for (const auto& heap : func.heap_objects) {
            ss << ",{\"id\":\"" << escapeJson(heap[0]) << "\"";
            ss << ",\"type\":\"heap_object\"";
            ss << ",\"heap_type\":\"" << escapeJson(heap[1]) << "\"";
            ss << ",\"function\":\"" << escapeJson(func.signature) << "\"";
            if (heap[2] != "-1") {
                ss << ",\"line\":" << heap[2];
                ss << ",\"column\":" << heap[3];
            }
            ss << "}";
        }
    }

    ss << "],\"edges\":[";

    bool firstEdge = true;
    auto edgeStart = [&ss, &firstEdge](const std::string& from, const std::string& to) {
        if (!firstEdge) ss << ",";
        firstEdge = false;
        ss << "{\"from\":\"" << escapeJson(from) << "\"";
        ss << ",\"to\":\"" << escapeJson(to) << "\"";
    };

    nextGlobalId = 0;

    for (const auto& func : state.functions) {
        size_t cfgEntryId = nextGlobalId++;
        edgeStart(func.signature, std::to_string(cfgEntryId));
        ss << ",\"relation\":\"contains\",\"confidence\":\"accurate\"}";

        for (size_t pi = 0; pi < func.parameters.size(); ++pi) {
            size_t paramId = nextGlobalId++;
            edgeStart(func.signature, std::to_string(paramId));
            ss << ",\"relation\":\"parameter_to\",\"confidence\":\"accurate\"}";
        }

        for (const auto& var : func.local_vars) {
            size_t varId = nextGlobalId++;
            if (var.defining_instr_id != 0) {
                edgeStart(std::to_string(varId), std::to_string(var.defining_instr_id));
                ss << ",\"relation\":\"defined_at\",\"confidence\":\"accurate\"}";
            }
        }

        std::set<std::string> knownVars;
        for (const auto& var : func.local_vars) knownVars.insert(var.name);
        for (const auto& param : func.parameters) knownVars.insert(param.first);

        for (const auto& bb : func.blocks) {
            edgeStart(std::to_string(cfgEntryId), std::to_string(bb.id));
            ss << ",\"relation\":\"contains\",\"confidence\":\"accurate\"}";

            for (size_t idx = 0; idx < bb.instructions.size(); ++idx) {
                const auto& instr = bb.instructions[idx];
                edgeStart(std::to_string(bb.id), std::to_string(instr.id));
                ss << ",\"relation\":\"contains\",\"confidence\":\"accurate\"}";

                if (instr.kind == "call" && !instr.call_target.empty()) {
                    edgeStart(std::to_string(instr.id), instr.call_target);
                    ss << ",\"relation\":\"calls\",\"confidence\":\"may\"}";

                    for (size_t ai = 0; ai < instr.call_args.size(); ++ai) {
                        std::string argText = instr.call_args[ai];
                        size_t s = argText.find_first_not_of(" \t\n\r");
                        size_t e = argText.find_last_not_of(" \t\n\r");
                        if (s == std::string::npos) continue;
                        argText = argText.substr(s, e - s + 1);
                        if (isSimpleIdentifier(argText)) {
                            edgeStart(std::to_string(instr.id), instr.call_target);
                            ss << ",\"relation\":\"argument_to\",\"confidence\":\"may\"";
                            ss << ",\"arg_index\":" << ai;
                            ss << ",\"arg_name\":\"" << escapeJson(argText) << "\"}";
                        }
                    }
                }

                if (instr.kind == "new" && !instr.new_type.empty()) {
                    edgeStart(std::to_string(instr.id), std::to_string(instr.id));
                    ss << ",\"relation\":\"points_to\",\"confidence\":\"accurate\"}";
                }

                if (instr.kind == "assign" && !instr.assigned_var.empty()) {
                    edgeStart(std::to_string(instr.id), std::to_string(instr.id));
                    ss << ",\"relation\":\"assigns\",\"confidence\":\"accurate\"}";

                    if (instr.text.find('(') != std::string::npos &&
                        instr.text.find(')') != std::string::npos) {
                        for (size_t pi = idx; pi > 0; pi--) {
                            const auto& prev = bb.instructions[pi - 1];
                            if (prev.kind == "call" && !prev.call_target.empty()) {
                                edgeStart(prev.call_target, std::to_string(instr.id));
                                ss << ",\"relation\":\"returns_to\",\"confidence\":\"may\"}";
                                break;
                            }
                        }
                    }

                    auto it = g_newInstrForAssign.find(instr.id);
                    if (it != g_newInstrForAssign.end()) {
                        edgeStart(std::to_string(instr.id), std::to_string(it->second));
                        ss << ",\"relation\":\"bridge\",\"confidence\":\"accurate\"}";
                    }
                }

                {
                    std::set<std::string> seen;
                    for (const auto& usedName : instr.used_vars) {
                        if (knownVars.count(usedName) && seen.insert(usedName).second) {
                            edgeStart(std::to_string(instr.id), std::to_string(instr.id));
                            ss << ",\"relation\":\"use\",\"confidence\":\"accurate\"";
                            ss << ",\"var_name\":\"" << escapeJson(usedName) << "\"}";
                        }
                    }
                }
            }

            if (bb.terminator_type == "jump") {
                edgeStart(std::to_string(bb.id), std::to_string(bb.terminator_jump_target));
                ss << ",\"relation\":\"control_flow\",\"confidence\":\"accurate\"";
                ss << ",\"branch\":\"unconditional\"}";
            } else if (bb.terminator_type == "branch") {
                edgeStart(std::to_string(bb.id), std::to_string(bb.terminator_true_bb));
                ss << ",\"relation\":\"control_flow\",\"confidence\":\"accurate\"";
                ss << ",\"branch\":\"true\",\"condition\":\"" << escapeJson(bb.terminator_condition) << "\"}";

                edgeStart(std::to_string(bb.id), std::to_string(bb.terminator_false_bb));
                ss << ",\"relation\":\"control_flow\",\"confidence\":\"accurate\"";
                ss << ",\"branch\":\"false\",\"condition\":\"" << escapeJson(bb.terminator_condition) << "\"}";
            }
        }

        for (const auto& call : func.calls) {
            edgeStart(func.signature, call);
            ss << ",\"relation\":\"calls\",\"confidence\":\"may\"}";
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
    g_newInstrForAssign.clear();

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
