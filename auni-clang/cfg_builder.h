#ifndef CFG_BUILDER_H
#define CFG_BUILDER_H

#include "cfg_data.h"
#include "clang-c/Index.h"

class CfgBuilder {
public:
    CfgBuilder(const std::string& funcSig);

    size_t nextBBId(const std::string& hint);
    size_t nextInstrId(const std::string& kind);

    BasicBlockInfo& currentBB();
    bool hasCurrentBB() const;

    void startBB(const std::string& hint);
    void finishCurrentBB();

    void setTerminatorJump(size_t target);
    void setTerminatorBranch(const std::string& condition,
                              size_t trueBB,
                              size_t falseBB);
    void setTerminatorReturn();
    void setTerminatorUnreachable();

    size_t addInstruction(const std::string& kind, const std::string& text,
                        CXSourceRange range);

    size_t addInstruction(const std::string& kind, const std::string& text,
                        CXSourceRange range,
                        const std::string& assigned_var,
                        const std::string& call_target,
                        const std::vector<std::string>& call_args);

    size_t addNewInstruction(const std::string& text, CXSourceRange range,
                                  const std::string& new_type);

    void addUsedVar(size_t instrId, const std::string& varName);

    std::vector<BasicBlockInfo> finish();

    const std::string& funcSig() const;

private:
    std::string funcSig_;
    size_t bbCounter_;
    size_t instrCounter_;
    BasicBlockInfo currentBB_;
    bool hasCurrentBB_ = false;
    std::vector<BasicBlockInfo> finishedBlocks_;
};

#endif
