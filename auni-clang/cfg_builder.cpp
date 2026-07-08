#include "cfg_builder.h"

CfgBuilder::CfgBuilder(const std::string& funcSig)
    : funcSig_(funcSig), bbCounter_(0), instrCounter_(0) {}

size_t CfgBuilder::nextBBId(const std::string& hint) {
    return bbCounter_++;
}

size_t CfgBuilder::nextInstrId(const std::string& kind) {
    return instrCounter_++;
}

BasicBlockInfo& CfgBuilder::currentBB() { return currentBB_; }
bool CfgBuilder::hasCurrentBB() const { return hasCurrentBB_; }

void CfgBuilder::startBB(const std::string& hint) {
    if (hasCurrentBB_ && !currentBB_.instructions.empty()) {
        if (currentBB_.terminator_type.empty()) {
            currentBB_.terminator_type = "jump";
            currentBB_.terminator_jump_target = 0;
        }
        finishedBlocks_.push_back(std::move(currentBB_));
    }
    currentBB_ = BasicBlockInfo();
    currentBB_.id = nextBBId(hint);
    currentBB_.label = hint;
    currentBB_.attributes["function"] = funcSig_;
    currentBB_.attributes["label"] = hint;
    hasCurrentBB_ = true;
}

void CfgBuilder::finishCurrentBB() {
    if (hasCurrentBB_) {
        finishedBlocks_.push_back(std::move(currentBB_));
        currentBB_ = BasicBlockInfo();
        hasCurrentBB_ = false;
    }
}

void CfgBuilder::setTerminatorJump(size_t target) {
    currentBB_.terminator_type = "jump";
    currentBB_.terminator_jump_target = target;
}

void CfgBuilder::setTerminatorBranch(const std::string& condition,
                          size_t trueBB,
                          size_t falseBB) {
    currentBB_.terminator_type = "branch";
    currentBB_.terminator_condition = condition;
    currentBB_.terminator_true_bb = trueBB;
    currentBB_.terminator_false_bb = falseBB;
}

void CfgBuilder::setTerminatorReturn() {
    currentBB_.terminator_type = "return";
}

void CfgBuilder::setTerminatorUnreachable() {
    currentBB_.terminator_type = "unreachable";
}

size_t CfgBuilder::addInstruction(const std::string& kind, const std::string& text,
                        CXSourceRange range) {
    InstructionInfo instr;
    instr.id = nextInstrId(kind);
    instr.kind = kind;
    instr.text = text;
    instr.attributes["kind"] = kind;
    instr.attributes["text"] = text;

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

    if (instr.has_location) {
        instr.attributes["start_line"] = std::to_string(instr.start.line);
        instr.attributes["start_column"] = std::to_string(instr.start.column);
        instr.attributes["end_line"] = std::to_string(instr.end.line);
        instr.attributes["end_column"] = std::to_string(instr.end.column);
    }

    size_t id = instr.id;
    currentBB_.instructions.push_back(std::move(instr));
    return id;
}

size_t CfgBuilder::addInstruction(const std::string& kind, const std::string& text,
                        CXSourceRange range,
                        const std::string& assigned_var,
                        const std::string& call_target,
                        const std::vector<std::string>& call_args) {
    InstructionInfo instr;
    instr.id = nextInstrId(kind);
    instr.kind = kind;
    instr.text = text;
    instr.assigned_var = assigned_var;
    instr.call_target = call_target;
    instr.call_args = call_args;
    instr.attributes["kind"] = kind;
    instr.attributes["text"] = text;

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

    if (instr.has_location) {
        instr.attributes["start_line"] = std::to_string(instr.start.line);
        instr.attributes["start_column"] = std::to_string(instr.start.column);
        instr.attributes["end_line"] = std::to_string(instr.end.line);
        instr.attributes["end_column"] = std::to_string(instr.end.column);
    }

    if (!assigned_var.empty()) {
        instr.attributes["assigned_var"] = assigned_var;
    }
    if (!call_target.empty()) {
        instr.attributes["call_target"] = call_target;
    }

    size_t id = instr.id;
    currentBB_.instructions.push_back(std::move(instr));
    return id;
}

size_t CfgBuilder::addNewInstruction(const std::string& text, CXSourceRange range,
                              const std::string& new_type) {
    InstructionInfo instr;
    instr.id = nextInstrId("new");
    instr.kind = "new";
    instr.text = text;
    instr.new_type = new_type;
    instr.attributes["kind"] = "new";
    instr.attributes["text"] = text;
    instr.attributes["new_type"] = new_type;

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

    if (instr.has_location) {
        instr.attributes["start_line"] = std::to_string(instr.start.line);
        instr.attributes["start_column"] = std::to_string(instr.start.column);
        instr.attributes["end_line"] = std::to_string(instr.end.line);
        instr.attributes["end_column"] = std::to_string(instr.end.column);
    }

    size_t id = instr.id;
    currentBB_.instructions.push_back(std::move(instr));
    return id;
}

void CfgBuilder::addUsedVar(size_t instrId, const std::string& varName) {
    for (auto& instr : currentBB_.instructions) {
        if (instr.id == instrId) {
            instr.used_vars.push_back(varName);
            return;
        }
    }
}

std::vector<BasicBlockInfo> CfgBuilder::finish() {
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

const std::string& CfgBuilder::funcSig() const { return funcSig_; }
