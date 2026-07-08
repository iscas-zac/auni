#ifndef CFG_DATA_H
#define CFG_DATA_H

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>
#include <array>
#include <cctype>
#include <set>
#include <map>
#include <fstream>
#include <sstream>
#include <algorithm>
#include <unordered_map>

extern std::unordered_map<size_t, size_t> g_newInstrForAssign;

struct Location {
    unsigned line;
    unsigned column;
    unsigned offset;
};

struct InstructionInfo {
    size_t id;
    std::string kind;
    std::string text;
    Location start;
    Location end;
    bool has_location;
    std::string assigned_var;
    std::string call_target;
    std::vector<std::string> call_args;
    std::vector<std::string> used_vars;
    std::string new_type;
    std::map<std::string, std::string> attributes;
};

struct BasicBlockInfo {
    size_t id;
    std::string label;
    std::vector<InstructionInfo> instructions;
    std::string terminator_type;
    std::string terminator_condition;
    size_t terminator_true_bb;
    size_t terminator_false_bb;
    size_t terminator_jump_target;
    std::map<std::string, std::string> attributes;
};

struct VarInfo {
    std::string name;
    std::string type;
    int start_line = -1, start_column = -1;
    int end_line = -1, end_column = -1;
    size_t defining_instr_id;
};

struct FunctionCfgInfo {
    std::string name;
    std::string signature;
    std::string return_type;
    std::vector<std::pair<std::string, std::string>> parameters;
    std::vector<std::array<int, 4>> parameter_spans;
    std::vector<VarInfo> local_vars;
    std::vector<std::string> calls;
    std::string source_file;
    bool is_method;
    std::string class_name;
    size_t entry_bb;
    int start_line = -1;
    int start_column = -1;
    int end_line = -1;
    int end_column = -1;
    int name_start_line = -1;
    int name_start_column = -1;
    int name_end_line = -1;
    int name_end_column = -1;
    std::vector<BasicBlockInfo> blocks;
    std::vector<std::array<std::string, 4>> heap_objects;
};

struct ParseState {
    std::string main_file;
    std::vector<FunctionCfgInfo> functions;
};

#endif
