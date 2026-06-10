# Aunic 数据结构文档

本文档描述 aunic 系统中所有核心图结构、gRPC 协议、CFG 中间表示及路径分析结构的字段定义。
每个结构均附有具体示例及其对应的原始输入。

---

## 目录

1. [图核心结构](#1-图核心结构)
2. [Fragment 传输结构](#2-fragment-传输结构)
3. [gRPC 协议](#3-grpc-协议)
4. [位置信息](#4-位置信息)
5. [CFG 中间表示](#5-cfg-中间表示)
6. [路径搜索结构](#6-路径搜索结构)
7. [可行性分析结构](#7-可行性分析结构)
8. [Executor 框架结构](#8-executor-框架结构)
9. [Provenance 追溯结构](#9-provenance-追溯结构)

---

## 1. 图核心结构

> 源码：`aunic/src/graph.rs`

### NodeId

```rust
pub struct NodeId(pub u64);
```

节点唯一标识，单调递增分配。

### NodeType

```rust
pub struct NodeType(pub String);
```

节点类型字符串，常见值：

| 值 | 含义 |
|---|---|
| `function` | C/C++ 函数 |
| `method` | Java 方法 |
| `basic_block` | 基本块 |
| `instruction` | 指令 |
| `class` | Java 类 |
| `field` | Java 字段 |
| `unknown` | 未确定类型（由 Edge 引用自动创建） |

### Node

```rust
pub struct Node {
    pub id: NodeId,
    pub node_type: NodeType,
    pub name: String,
    pub source_location: Option<FilePosition>,
    pub binary_offset: Option<u64>,
    pub attributes: HashMap<String, String>,
}
```

**示例** — C 函数 `dispatchCommand` 的入口基本块节点：

```json
{
  "id": 42,
  "node_type": "basic_block",
  "name": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring__BB0",
  "source_location": null,
  "binary_offset": null,
  "attributes": {
    "tool": "cfg_builder",
    "function": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring",
    "label": "entry",
    "source_file": "examples/cfg_path_example/c-src/pathanalyzer.c"
  }
}
```

**对应原始输入**（C 源码）：

```c
JNIEXPORT jstring JNICALL Java_com_example_cfg_PathAnalyzer_dispatchCommand(
    JNIEnv *env, jobject obj, jstring cmd, jint arg) {
    const char *command = (*env)->GetStringUTFChars(env, cmd, NULL);
    char result[256];
    if (arg <= 0) { ... }
    ...
}
```

**示例** — instruction 节点：

```json
{
  "id": 47,
  "node_type": "instruction",
  "name": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring__BB0__i2_condition",
  "source_location": {
    "file_id": 0,
    "range": {
      "start": { "line": 39, "column": 9, "offset": 1200 },
      "end": { "line": 39, "column": 18, "offset": 1210 }
    }
  },
  "binary_offset": null,
  "attributes": {
    "tool": "cfg_builder",
    "kind": "condition",
    "text": "arg <= 0",
    "start_line": "39",
    "start_column": "9",
    "start_offset": "1200",
    "end_line": "39",
    "end_column": "18",
    "end_offset": "1210",
    "source_file": "examples/cfg_path_example/c-src/pathanalyzer.c"
  }
}
```

**对应原始输入**：

```c
    if (arg <= 0) {  // 第 39 行
```

### Relation

```rust
pub struct Relation(pub String);
```

字符串化 newtype，支持任意关系扩展。预定义常量提供标准关系的类型安全访问：

| 常量 | 字符串值 | 含义 |
|---|---|---|
| `CALLS` | `"calls"` | 函数/指令调用 |
| `CONTAINS` | `"contains"` | 包含关系（函数→基本块→指令） |
| `ENTRY_OF` | `"entry_of"` | 入口标记（基本块→函数） |
| `EXIT_OF` | `"exit_of"` | 出口标记（基本块→函数） |
| `POINTS_TO` | `"points_to"` | 指向关系 |
| `RETURNS_TO` | `"returns_to"` | 返回关系 |
| `PARAMETER_TO` | `"parameter_to"` | 参数关系 |
| `ARGUMENT_TO` | `"argument_to"` | 实参关系 |
| `FIELD_ACCESS` | `"field_access"` | 字段访问 |
| `DATA_FLOW` | `"data_flow"` | 数据流 |
| `CONTROL_FLOW` | `"control_flow"` | 通用控制流（保留，用于向后兼容） |
| `CF_TRUE` | `"cf_true"` | 条件成立时的跳转（if-then） |
| `CF_FALSE` | `"cf_false"` | 条件不成立时的跳转（if-else） |
| `CF_UNCONDITIONAL` | `"cf_unconditional"` | 无条件跳转（goto/break/continue） |
| `CF_SWITCH` | `"cf_switch"` | switch case 跳转 |
| `CF_DEFAULT` | `"cf_default"` | switch default 跳转 |
| `CF_RETURN_FROM_CALL` | `"cf_return_from_call"` | 函数调用返回后继续 |
| `THROWS` | `"throws"` | 抛出异常（Java） |
| `CATCHES` | `"catches"` | 捕获异常（Java） |
| `ALIAS` | `"alias"` | 别名 |
| `REFERENCES` | `"references"` | 引用 |
| `FLOW_TO` | `"flow_to"` | 流向 |
| `JNI_BRIDGE` | `"jni_bridge"` | JNI 桥接 |
| `COMMAND_CALL` | `"command_call"` | 命令调用 |
| `PORT_BIND` | `"port_bind"` | 端口绑定 |
| `PORT_CONNECT` | `"port_connect"` | 端口连接 |

便捷构造方法：`Relation::calls()`、`Relation::contains()` 等。

自定义关系可直接构造：`Relation::new("my_custom_relation")`。

`from_name()` 方法处理旧名称兼容（如 `"pointsto"` → `"points_to"`）。

### Confidence

```rust
pub enum Confidence {
    Accurate,   // "accurate" — 确定性结论
    Must,       // "must"     — 必然成立
    May,        // "may"      — 可能成立
    MustNot,    // "must_not" — 必然不成立
    Probably,   // "probably" — 大概率成立
}
```

### Edge

```rust
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    pub relation: Relation,
    pub confidence: Confidence,
    pub provenance: Provenance,
    pub attributes: HashMap<String, String>,
}
```

**示例** — 条件分支 control_flow 边（true 分支）：

```json
{
  "from": 42,
  "to": 55,
  "relation": "control_flow",
  "confidence": "accurate",
  "provenance": { "id": "a1b2c3d4-5678", "tool_name": "cfg_builder", ... },
  "attributes": {
    "branch": "true",
    "condition": "arg <= 0"
  }
}
```

**对应原始输入**：

```c
    if (arg <= 0) {  // BB0 --control_flow(true)--> BB1
```

**示例** — 条件分支 control_flow 边（false 分支）：

```json
{
  "from": 42,
  "to": 60,
  "relation": "control_flow",
  "confidence": "accurate",
  "provenance": { ... },
  "attributes": {
    "branch": "false",
    "condition": "arg <= 0"
  }
}
```

**示例** — calls 边（指令调用函数）：

```json
{
  "from": 48,
  "to": 70,
  "relation": "calls",
  "confidence": "may",
  "provenance": { ... },
  "attributes": {}
}
```

**对应原始输入**：

```c
    strcmp(command, "square") == 0  // i2_call 指令 --calls--> strcmp 函数
```

**示例** — contains 边（函数包含基本块）：

```json
{
  "from": 10,
  "to": 42,
  "relation": "contains",
  "confidence": "accurate",
  "provenance": { ... },
  "attributes": {}
}
```

### Edge.attributes 常见键值

| 键 | 值域 | 出现场景 |
|---|---|---|
| `branch` | `"true"`, `"false"`, `"unconditional"`, `"case_..."`, `"default"`, `"return_from_call"` | `control_flow` 边 |
| `condition` | 条件表达式文本 | `control_flow` 分支边 |
| `tool` | 工具名 | 所有边（merge 时移除，不保留到 Graph Edge） |

### RichPath

```rust
pub struct RichPath {
    pub base: Vec<NodeId>,
    pub cycles: Vec<CycleAnchor>,
    pub unreachable: bool,
}
```

**示例** — 从 `analyzePath` 到 `classifyValue` 的最短路径：

```json
{
  "base": [5, 12, 18, 25],
  "cycles": [
    { "anchor_index": 2, "cycle": [18, 20, 22, 18] }
  ],
  "unreachable": false
}
```

**对应原始输入**：

```
查询: analyzePath --calls--> classifyValue
路径: analyzePath -> BB0 -> BB1(if_then) -> BB5(foreach_header) -> classifyValue
循环: foreach_header -> foreach_body -> foreach_header
```

### CycleAnchor

```rust
pub struct CycleAnchor {
    pub anchor_index: usize,
    pub cycle: Vec<NodeId>,
}
```

`anchor_index` 是 `base` 路径中循环入口节点的位置，`cycle` 是循环体节点序列（首尾相同）。

---

## 2. Fragment 传输结构

> 源码：`aunic/src/orchestrator.rs`
>
> Fragment 是 Executor 输出到 GlobalBlackboard 的中间格式，merge 后转换为 Graph 中的 Node/Edge。

### FragmentNode

```rust
pub struct FragmentNode {
    pub id: String,
    pub node_type: String,
    pub attributes: HashMap<String, String>,
}
```

**示例** — Java 方法的基本块 FragmentNode：

```json
{
  "id": "processWithFallback(String,int):String__BB0",
  "node_type": "basic_block",
  "attributes": {
    "tool": "cfg_builder",
    "function": "processWithFallback(String,int):String",
    "label": "entry",
    "source_file": "examples/cfg_path_example/java-src/com/example/cfg/PathAnalyzer.java"
  }
}
```

**对应原始输入**（Java 源码）：

```java
public String processWithFallback(String cmd, int arg) {
    String result = dispatchCommand(cmd, arg);
    ...
}
```

### FragmentEdge

```rust
pub struct FragmentEdge {
    pub from: String,
    pub to: String,
    pub relation: String,
    pub confidence: String,
    pub attributes: HashMap<String, String>,
}
```

**示例** — JNI 调用边（Java 方法调用 C 函数）：

```json
{
  "from": "processWithFallback(String,int):String__BB0__i0_call",
  "to": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring",
  "relation": "calls",
  "confidence": "may",
  "attributes": {
    "tool": "jni_linker"
  }
}
```

**对应原始输入**：

```java
String result = dispatchCommand(cmd, arg);  // Java native 方法 -> C JNI 函数
```

### FragmentNode.attributes 常见键值

| 键 | 值域 | 出现场景 |
|---|---|---|
| `tool` | 工具名 | 所有节点 |
| `function` | 函数签名 | `basic_block` |
| `label` | BB 标签 | `basic_block` |
| `kind` | `assign`, `call`, `condition`, `return`, `load`, `store`, `phi`, `other` | `instruction` |
| `text` | 指令文本 | `instruction` |
| `start_line` | 行号（0-based） | `instruction`（有位置信息时） |
| `start_column` | 列号（0-based） | `instruction` |
| `start_offset` | 字符偏移 | `instruction` |
| `end_line` | 行号 | `instruction` |
| `end_column` | 列号 | `instruction` |
| `end_offset` | 字符偏移 | `instruction` |
| `source_file` | 源文件路径 | `basic_block`, `instruction` |
| `native_name` | JNI 原生函数名 | `method`（native 方法） |
| `return_type` | 返回类型 | `method`, `function` |

### FragmentEdge.attributes 常见键值

| 键 | 值域 | 出现场景 |
|---|---|---|
| `tool` | 工具名 | 所有边 |
| `branch` | `"true"`, `"false"`, `"unconditional"`, `"case_..."`, `"default"`, `"return_from_call"` | `control_flow` 边 |
| `condition` | 条件表达式文本 | `control_flow` 分支边 |

> **注意**：Fragment merge 到 Graph 时，`tool` 和 `tool_version` 被提取到 Provenance 中，不再保留在 Edge.attributes；其余 attributes 全部保留。

---

## 3. gRPC 协议

> 源码：`proto/aunic.proto`

### 服务定义

```protobuf
service AnalysisOrchestrator {
  rpc ConnectWorker(stream WorkerMessage) returns (stream OrchestrationMessage);
}
```

双向流式通信：Worker 发送 `WorkerMessage`，Orchestrator 返回 `OrchestrationMessage`。

### WorkerMessage

```protobuf
message WorkerMessage {
  string worker_id = 1;
  oneof payload {
    WorkerReady ready = 2;
    TaskYield yield = 3;
    GraphFragment fragment = 4;
    TaskCompleted completed = 5;
    WorkerLog log = 6;
  }
}
```

**示例** — Worker 提交图片段：

```json
{
  "worker_id": "clang-worker-1",
  "fragment": {
    "trace_id": "parse-pathanalyzer",
    "nodes": [
      {
        "id": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring",
        "node_type": "function",
        "attributes": { "source_file": "pathanalyzer.c" }
      }
    ],
    "edges": [
      {
        "from": "dispatchCommand__BB0",
        "to": "dispatchCommand__BB1",
        "relation": "control_flow",
        "confidence": "accurate",
        "attributes": { "branch": "true", "condition": "arg <= 0" }
      }
    ]
  }
}
```

**对应原始输入**：Worker 解析 `pathanalyzer.c` 后产生的 FragmentNode/FragmentEdge 序列。

### OrchestrationMessage

```protobuf
message OrchestrationMessage {
  string trace_id = 1;
  oneof payload {
    StartTaskCommand start_task = 2;
    ResumeTaskCommand resume_task = 3;
    ShutdownCommand shutdown = 4;
  }
}
```

**示例** — 启动任务：

```json
{
  "trace_id": "parse-pathanalyzer",
  "start_task": {
    "interaction_type": "parse",
    "parameters": {
      "source": "examples/cfg_path_example/c-src/pathanalyzer.c",
      "language": "c"
    }
  }
}
```

### GraphFragment (proto)

```protobuf
message GraphFragment {
  string trace_id = 1;
  repeated Node nodes = 2;
  repeated Edge edges = 3;
}
```

### Node (proto)

```protobuf
message Node {
  string id = 1;
  string node_type = 2;
  map<string, string> attributes = 6;
}
```

### Edge (proto)

```protobuf
message Edge {
  string from = 1;
  string to = 2;
  string relation = 3;
  string confidence = 4;
  map<string, string> attributes = 5;
}
```

### WorkerReady

```protobuf
message WorkerReady {
  string engine_version = 1;
  int32 max_concurrrent_tasks = 2;
}
```

**示例**：

```json
{ "engine_version": "0.1.0", "max_concurrrent_tasks": 4 }
```

### TaskYield

```protobuf
message TaskYield {
  string trace_id = 1;
  string current_function = 2;
  string yield_reason = 3;
}
```

**示例** — Worker 需要额外信息才能继续：

```json
{
  "trace_id": "analyze-flow-42",
  "current_function": "processWithFallback",
  "yield_reason": "need_type_info"
}
```

### TaskCompleted

```protobuf
message TaskCompleted {
  string trace_id = 1;
  bool success = 2;
  string error_message = 3;
  string simple_text = 4;
}
```

### ResumeTaskCommand

```protobuf
message ResumeTaskCommand {
  string target_function = 1;
}
```

### ShutdownCommand

```protobuf
message ShutdownCommand {
  string reason = 1;
}
```

### WorkerLog

```protobuf
message WorkerLog {
  enum LogLevel { INFO = 0; WARN = 1; ERROR = 2; }
  LogLevel level = 1;
  string message = 2;
}
```

---

## 4. 位置信息

> 源码：`aunic/src/location.rs`

### FileId

```rust
pub struct FileId(pub u32);
```

文件标识，由调用方分配。在 CFG builder 中通常使用 `FileId(0)`。

### TextPosition

```rust
pub struct TextPosition {
    pub line: u32,      // 0-based 行号
    pub column: u32,    // 0-based 列号
    pub offset: usize,  // 从文件开头的字符偏移
}
```

### TextRange

```rust
pub struct TextRange {
    pub start: TextPosition,
    pub end: TextPosition,
}
```

### FilePosition

```rust
pub struct FilePosition {
    pub file_id: FileId,
    pub range: TextRange,
}
```

**示例** — 对应 Java 源码第 34 行第 9 列的 `dispatchCommand` 调用：

```json
{
  "file_id": 0,
  "range": {
    "start": { "line": 33, "column": 8, "offset": 847 },
    "end": { "line": 33, "column": 42, "offset": 881 }
  }
}
```

**对应原始输入**：

```java
        String result = dispatchCommand(cmd, arg);  // 第 34 行
```

---

## 5. CFG 中间表示

> 源码：`aunic/executors/src/cfg_builder/mod.rs`
>
> CFG builder 将源码解析为 FunctionCfg，再通过 `to_fragments()` 转换为 FragmentNode/FragmentEdge 序列。

### CFG 图结构层次

CFG 在全局图中形成三层包含层次，通过 `contains` 边连接：

```
function/method
  │
  ├── contains ──▶ basic_block (BB0)
  │                   │
  │                   ├── contains ──▶ instruction (i0_assign)
  │                   ├── contains ──▶ instruction (i1_call)
  │                   └── contains ──▶ instruction (i2_condition)
  │
  ├── contains ──▶ basic_block (BB1)
  │                   └── ...
  └── contains ──▶ basic_block (BB2)
                      └── ...
```

**入口/出口标记**（不再使用 `cfg_entry` 伪节点）：

| 关系 | 方向 | 含义 |
|---|---|---|
| `contains` | function → basic_block | 函数包含基本块 |
| `contains` | basic_block → instruction | 基本块包含指令 |
| `entry_of` | basic_block → function | 标记入口基本块 |
| `exit_of` | basic_block → function | 标记出口基本块（return/throw/unreachable） |
| `cf_true` | basic_block → basic_block | 条件成立时跳转 |
| `cf_false` | basic_block → basic_block | 条件不成立时跳转 |
| `cf_unconditional` | basic_block → basic_block | 无条件跳转 |
| `cf_switch` | basic_block → basic_block | switch case 跳转 |
| `cf_default` | basic_block → basic_block | switch default 跳转 |
| `cf_return_from_call` | basic_block → basic_block | 函数调用返回后继续 |
| `throws` | basic_block → function | 抛出异常（Java） |
| `catches` | basic_block → basic_block | 捕获异常（Java） |
| `calls` | instruction → function | 指令调用函数 |

**层次查询 API**（`Graph` 方法）：

| 方法 | 说明 |
|---|---|
| `children(parent_id, relation)` | 获取指定关系下的子节点列表 |
| `parent(child_id, relation)` | 获取指定关系下的父节点 |
| `contains_node(parent_id, child_id)` | 检查直接包含关系 |
| `entry_block(function_id)` | 获取函数入口基本块 |
| `exit_blocks(function_id)` | 获取函数出口基本块列表 |
| `belongs_to(node_id, ancestor_id)` | 沿 contains 链向上查找祖先 |

### FunctionCfg

```rust
pub struct FunctionCfg {
    pub function_name: String,
    pub function_signature: String,
    pub entry_bb: String,
    pub blocks: HashMap<String, BasicBlock>,
    pub location: Option<FilePosition>,
    pub source_file: Option<String>,
}
```

**示例** — C 函数 `dispatchCommand` 的 CFG：

```json
{
  "function_name": "Java_com_example_cfg_PathAnalyzer_dispatchCommand",
  "function_signature": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring",
  "entry_bb": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring__BB0",
  "blocks": {
    "...__BB0": { "id": "...__BB0", "label": "entry", "parent_function": "...", "instructions": [...], "terminator": { "Branch": { ... } } },
    "...__BB1": { ... },
    "...__BB2": { ... }
  },
  "location": { "file_id": 0, "range": { "start": { "line": 35, ... }, "end": { ... } } },
  "source_file": "examples/cfg_path_example/c-src/pathanalyzer.c"
}
```

**对应原始输入**：

```c
JNIEXPORT jstring JNICALL Java_com_example_cfg_PathAnalyzer_dispatchCommand(
    JNIEnv *env, jobject obj, jstring cmd, jint arg) {
    ...
}
```

### BasicBlock

```rust
pub struct BasicBlock {
    pub id: String,
    pub label: String,
    pub parent_function: String,
    pub instructions: Vec<Instruction>,
    pub terminator: Terminator,
}
```

**示例**：

```json
{
  "id": "dispatchCommand__BB0",
  "label": "entry",
  "parent_function": "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring",
  "instructions": [
    { "id": "...__BB0__i0_assign", "kind": "Assign", "text": "const char *command = (*env)->GetStringUTFChars(env, cmd, NULL)", "location": { ... } },
    { "id": "...__BB0__i1_assign", "kind": "Assign", "text": "char result[256]", "location": { ... } },
    { "id": "...__BB0__i2_condition", "kind": "Condition", "text": "arg <= 0", "location": { ... } }
  ],
  "terminator": { "Branch": { "condition": "arg <= 0", "true_bb": "...__BB1", "false_bb": "...__BB2" } }
}
```

**对应原始输入**：

```c
    const char *command = (*env)->GetStringUTFChars(env, cmd, NULL);
    char result[256];
    if (arg <= 0) {
```

### Instruction

```rust
pub struct Instruction {
    pub id: String,
    pub kind: InstructionKind,
    pub text: String,
    pub location: Option<FilePosition>,
}
```

### InstructionKind

```rust
pub enum InstructionKind {
    Assign,     // 赋值
    Call,       // 函数调用
    Condition,  // 条件判断
    Return,     // 返回
    Load,       // 读取
    Store,      // 写入
    Phi,        // SSA phi 节点
    Other,      // 其他
}
```

### Terminator

```rust
pub enum Terminator {
    Jump(String),
    Branch { condition: String, true_bb: String, false_bb: String },
    Switch { expr: String, cases: Vec<(String, String)>, default: Option<String> },
    Return(Option<String>),
    Throw { exception_type: String },
    CallReturn { target: String, return_bb: String },
    Unreachable,
}
```

**示例** — Branch terminator：

```json
{
  "Branch": {
    "condition": "strcmp(command, \"square\") == 0",
    "true_bb": "dispatchCommand__BB2",
    "false_bb": "dispatchCommand__BB3"
  }
}
```

**对应原始输入**：

```c
    if (strcmp(command, "square") == 0) {
```

**示例** — Switch terminator：

```json
{
  "Switch": {
    "expr": "cmd_type",
    "cases": [
      ["1", "process__BB3"],
      ["2", "process__BB4"]
    ],
    "default": "process__BB5"
  }
}
```

**对应原始输入**：

```c
    switch (cmd_type) {
        case 1: ...
        case 2: ...
        default: ...
    }
```

---

## 6. 路径搜索结构

> 源码：`aunic/src/executor/cfg_intra_path.rs`, `cfg_inter_path.rs`

### InstructionInfo

```rust
pub struct InstructionInfo {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub file: Option<String>,
    pub start_line: Option<u32>,
    pub start_column: Option<u32>,
    pub start_offset: Option<usize>,
    pub end_line: Option<u32>,
    pub end_column: Option<u32>,
    pub end_offset: Option<usize>,
}
```

**示例** — Java 方法中调用 `dispatchCommand` 的指令：

```json
{
  "id": "processWithFallback(String,int):String__BB0__i0_call",
  "kind": "call",
  "text": "dispatchCommand",
  "file": "examples/cfg_path_example/java-src/com/example/cfg/PathAnalyzer.java",
  "start_line": 33,
  "start_column": 8,
  "start_offset": 847,
  "end_line": 33,
  "end_column": 42,
  "end_offset": 881
}
```

**对应原始输入**：

```java
        String result = dispatchCommand(cmd, arg);  // 第 34 行（0-based: 33）
```

### CallStackEntry

```rust
pub struct CallStackEntry {
    pub caller_bb: NodeId,
    pub return_bbs: Vec<NodeId>,
    pub post_call_details: Vec<InstructionInfo>,
    pub post_call_instrs: Vec<String>,
}
```

**示例** — 从 `main` 调用 `processWithFallback` 时的调用栈条目：

```json
{
  "caller_bb": 3,
  "return_bbs": [4],
  "post_call_details": [
    { "id": "main__BB0__i9_call", "kind": "call", "text": "println", ... }
  ],
  "post_call_instrs": ["main__BB0__i9_call"]
}
```

**对应原始输入**：

```java
        String dispatched = analyzer.processWithFallback("factorial", 6);  // i8_call
        System.out.println("dispatch result: " + dispatched);               // i9_call (post-call)
```

### SearchState

```rust
pub struct SearchState {
    pub current_bb: NodeId,
    pub call_stack: Vec<CallStackEntry>,
    pub bb_path: Vec<String>,
    pub instructions: Vec<String>,
    pub instruction_details: Vec<InstructionInfo>,
    pub depth: usize,
    pub visited_in_func: HashSet<NodeId>,
}
```

### CfgPath

```rust
pub struct CfgPath {
    pub bb_sequence: Vec<String>,
    pub instructions: Vec<String>,
    pub instruction_details: Vec<InstructionInfo>,
    pub branch_decisions: Vec<(String, bool)>,
    pub loop_iterations: Vec<(String, usize)>,
}
```

**示例** — 从 `main` 到 `strcmp` 的跨语言路径：

```json
{
  "bb_sequence": [
    "main__BB0",
    "processWithFallback(String,int):String__BB0",
    "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring__BB0",
    "Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *,jobject,jstring,jint):jstring__BB1"
  ],
  "instructions": [
    "main__BB0__i0_assign",
    "main__BB0__i8_call",
    "processWithFallback__BB0__i0_call",
    "dispatchCommand__BB0__i0_assign",
    "dispatchCommand__BB0__i2_condition",
    "dispatchCommand__BB1__i0_call"
  ],
  "instruction_details": [
    { "id": "main__BB0__i0_assign", "kind": "assign", "text": "PathAnalyzer analyzer = new PathAnalyzer()", "file": "PathAnalyzer.java", ... },
    { "id": "main__BB0__i8_call", "kind": "call", "text": "processWithFallback", "file": "PathAnalyzer.java", ... },
    { "id": "...__i0_call", "kind": "call", "text": "dispatchCommand", "file": "PathAnalyzer.java", ... },
    { "id": "...__i0_assign", "kind": "assign", "text": "const char *command = ...", "file": "pathanalyzer.c", ... },
    { "id": "...__i2_condition", "kind": "condition", "text": "arg <= 0", "file": "pathanalyzer.c", ... },
    { "id": "...__i0_call", "kind": "call", "text": "strcmp", "file": "pathanalyzer.c", ... }
  ],
  "branch_decisions": [],
  "loop_iterations": []
}
```

**对应原始输入**：

```
查询: main --interprocedural--> strcmp
路径: main -> processWithFallback -> dispatchCommand(C) -> strcmp
```

### CfgPathResult

```rust
pub struct CfgPathResult {
    pub from_function: String,
    pub to_function: String,
    pub strategy: String,
    pub paths: Vec<CfgPath>,
    pub timed_out: bool,
    pub explored_nodes: usize,
}
```

**示例**：

```json
{
  "from_function": "main",
  "to_function": "strcmp",
  "strategy": "shortest",
  "paths": [ ... ],
  "timed_out": false,
  "explored_nodes": 15
}
```

---

## 7. 可行性分析结构

> 源码：`aunic/src/executor/cfg_feasibility.rs`

### BranchSide

```rust
pub enum BranchSide {
    True,    // "true"  — 走条件为真的分支
    False,   // "false" — 走条件为假的分支
}
```

### BranchDecision

```rust
pub struct BranchDecision {
    pub condition_text: String,
    pub branch_taken: BranchSide,
    pub instruction_id: String,
    pub bb_from: String,
    pub bb_to: String,
    pub source_file: Option<String>,
    pub source_line: Option<u32>,
}
```

**示例** — `arg <= 0` 走 false 分支：

```json
{
  "condition_text": "arg <= 0",
  "branch_taken": "False",
  "instruction_id": "dispatchCommand__BB0__i2_condition",
  "bb_from": "dispatchCommand__BB0",
  "bb_to": "dispatchCommand__BB2",
  "source_file": "examples/cfg_path_example/c-src/pathanalyzer.c",
  "source_line": 39
}
```

**对应原始输入**：

```c
    if (arg <= 0) {  // 走 false 分支，即 arg > 0
```

### ConstraintOp

```rust
pub enum ConstraintOp {
    Eq,   // "=="
    Ne,   // "!="
    Lt,   // "<"
    Gt,   // ">"
    Le,   // "<="
    Ge,   // ">="
}
```

### PathConstraint

```rust
pub struct PathConstraint {
    pub variable: String,
    pub op: ConstraintOp,
    pub value: String,
    pub origin_decision: usize,
    pub source_file: Option<String>,
    pub source_line: Option<u32>,
}
```

**示例** — 从 `strcmp(command, "square") == 0` 走 false 分支推导出的约束：

```json
{
  "variable": "command",
  "op": "Ne",
  "value": "\"square\"",
  "origin_decision": 1,
  "source_file": "examples/cfg_path_example/c-src/pathanalyzer.c",
  "source_line": 40
}
```

**对应原始输入**：

```c
    } else if (strcmp(command, "square") == 0) {  // 走 false → command != "square"
```

### VariableAssignment

```rust
pub struct VariableAssignment {
    pub variable: String,
    pub value: String,
    pub type_hint: Option<String>,
    pub source: String,
}
```

**示例** — 满足约束的可行解：

```json
{
  "variable": "command",
  "value": "\"cube\"",
  "type_hint": null,
  "source": "decision[1]"
}
```

**对应原始输入**：约束 `command != "square"` 的一个可行赋值。

### EnvConditionKind

```rust
pub enum EnvConditionKind {
    GlobalVariable,   // "global_var"
    FileSystem,       // "filesystem"
    TimeZone,         // "timezone"
    Custom(String),   // "custom:..."
}
```

### EnvCondition

```rust
pub struct EnvCondition {
    pub kind: EnvConditionKind,
    pub key: String,
    pub value: String,
    pub required: bool,
}
```

**示例**（扩展接口，当前未使用）：

```json
{
  "kind": "GlobalVariable",
  "key": "argc",
  "value": ">0",
  "required": true
}
```

### FeasibilityStatus

```rust
pub enum FeasibilityStatus {
    Feasible,     // "FEASIBLE"   — 存在满足约束的变量赋值
    Infeasible,   // "INFEASIBLE" — 约束存在冲突
    Unknown,      // "UNKNOWN"    — 无约束或无法判断
}
```

### ConflictInfo

```rust
pub struct ConflictInfo {
    pub constraint_a: usize,
    pub constraint_b: usize,
    pub reason: String,
}
```

**示例** — 同一变量的矛盾约束：

```json
{
  "constraint_a": 0,
  "constraint_b": 2,
  "reason": "command == \"square\" but also command != \"square\""
}
```

### FeasibilityResult

```rust
pub struct FeasibilityResult {
    pub status: FeasibilityStatus,
    pub branch_decisions: Vec<BranchDecision>,
    pub constraints: Vec<PathConstraint>,
    pub variable_assignments: Vec<VariableAssignment>,
    pub env_conditions: Vec<EnvCondition>,
    pub conflicts: Vec<ConflictInfo>,
}
```

**示例** — 可行路径：

```json
{
  "status": "Feasible",
  "branch_decisions": [
    { "condition_text": "arg <= 0", "branch_taken": "False", ... },
    { "condition_text": "strcmp(command, \"square\") == 0", "branch_taken": "False", ... }
  ],
  "constraints": [
    { "variable": "arg", "op": "Gt", "value": "0", "origin_decision": 0, ... },
    { "variable": "command", "op": "Ne", "value": "\"square\"", "origin_decision": 1, ... }
  ],
  "variable_assignments": [
    { "variable": "arg", "value": "1", "type_hint": null, "source": "decision[0]" },
    { "variable": "command", "value": "\"cube\"", "type_hint": null, "source": "decision[1]" }
  ],
  "env_conditions": [],
  "conflicts": []
}
```

**对应原始输入**：

```
路径: dispatchCommand__BB0 -> BB2(arg>0) -> BB3(not square) -> ...
分支: arg<=0→FALSE, strcmp(command,"square")==0→FALSE
```

---

## 8. Executor 框架结构

> 源码：`aunic/src/executor/mod.rs`

### DataType

```rust
pub enum DataType {
    SourceCode { languages: Vec<String> },
    GraphNodes { node_types: Vec<String> },
    GraphEdges { relations: Vec<String> },
    QueryResult,
    Custom(String),
}
```

### DataDescriptor

```rust
pub struct DataDescriptor {
    pub name: String,
    pub data_type: DataType,
    pub from: Option<String>,
}
```

**示例** — CFG 路径搜索的输入描述：

```json
{
  "name": "cfg_nodes",
  "data_type": { "GraphNodes": { "node_types": ["basic_block", "instruction"] } },
  "from": null
}
```

### ExecutorDescriptor

```rust
pub struct ExecutorDescriptor {
    pub name: String,
    pub version: String,
    pub executor_type: String,
    pub inputs: Vec<DataDescriptor>,
    pub outputs: Vec<DataDescriptor>,
    pub environment: EnvironmentConfig,
    pub incremental: bool,
    pub spawn_thread: bool,
}
```

**示例** — CFG 可行性分析 Executor：

```json
{
  "name": "cfg_feasibility",
  "version": "0.1.0",
  "executor_type": "cfg_feasibility",
  "inputs": [
    { "name": "cfg_nodes", "data_type": { "GraphNodes": { "node_types": ["basic_block", "instruction"] } }, "from": null },
    { "name": "cfg_edges", "data_type": { "GraphEdges": { "relations": ["control_flow", "calls"] } }, "from": null }
  ],
  "outputs": [
    { "name": "feasibility", "data_type": "QueryResult", "from": null }
  ],
  "environment": { "working_directory": "", "env_vars": {}, "env_inherit": [] },
  "incremental": false,
  "spawn_thread": false
}
```

### ExecutorTaskConfig

```rust
pub struct ExecutorTaskConfig {
    pub name: String,
    pub source: String,
    pub language: String,
    pub params: HashMap<String, String>,
    pub environment: EnvironmentConfig,
}
```

**示例** — TOML 中定义的任务：

```toml
[[executors.cfg_feasibility.tasks]]
name = "feasibility-dispatch-to-strcmp"
params = { from = "dispatchCommand", to = "strcmp", strategy = "all_paths" }
```

对应结构：

```json
{
  "name": "feasibility-dispatch-to-strcmp",
  "source": "",
  "language": "",
  "params": {
    "from": "dispatchCommand",
    "to": "strcmp",
    "strategy": "all_paths"
  },
  "environment": { "working_directory": "", "env_vars": {}, "env_inherit": [] }
}
```

### ExecutorOutput

```rust
pub struct ExecutorOutput {
    pub task_name: String,
    pub success: bool,
    pub nodes_added: usize,
    pub edges_added: usize,
    pub error: Option<String>,
    pub artifacts: HashMap<String, String>,
    pub provenance: Option<Provenance>,
}
```

**示例** — 可行性分析结果：

```json
{
  "task_name": "feasibility-dispatch-to-strcmp",
  "success": true,
  "nodes_added": 0,
  "edges_added": 0,
  "error": null,
  "artifacts": {
    "from": "dispatchCommand",
    "to": "strcmp",
    "strategy": "all_paths",
    "path_count": "4",
    "feasible_count": "4",
    "infeasible_count": "0",
    "unknown_count": "0",
    "path_0_status": "FEASIBLE",
    "path_0_decisions": "arg <= 0->false",
    "path_0_assignments": "",
    "path_1_status": "FEASIBLE",
    "path_1_decisions": "arg <= 0->false;strcmp(command, \"square\") == 0->false",
    "path_1_assignments": "command!=\"square\""
  },
  "provenance": { ... }
}
```

### EnvironmentConfig

```rust
pub struct EnvironmentConfig {
    pub working_directory: String,
    pub env_vars: HashMap<String, String>,
    pub env_inherit: Vec<String>,
}
```

**示例** — TOML 中的环境配置：

```toml
[executors.c_clang_analyzer]
executable = "$AUNI_PROJECT_ROOT/auni-clang/build/auni-clang-worker"
args = ["-I", "$CONDA_PREFIX/lib/clang/22/include"]
```

对应结构：

```json
{
  "working_directory": "",
  "env_vars": {},
  "env_inherit": []
}
```

> 环境变量 `$AUNI_PROJECT_ROOT` 和 `$CONDA_PREFIX` 在运行时通过 `ResolvedEnvironment.expand()` 展开。

---

## 9. Provenance 追溯结构

> 源码：`aunic/src/graph.rs`

### Provenance

```rust
pub struct Provenance {
    pub id: String,
    pub tool_name: String,
    pub tool_version: String,
    pub compilation_phase: String,
    pub command: String,
    pub environment: String,
    pub toolchain_version: String,
    pub timestamp: u64,
    pub source_hashes: HashMap<String, String>,
    pub git_commit: Option<String>,
    pub dependency_ids: Vec<String>,
    pub tool_dependencies: Option<String>,
}
```

**示例** — CFG builder 的 Provenance：

```json
{
  "id": "a1b2c3d4-5678",
  "tool_name": "cfg_builder",
  "tool_version": "0.1.0",
  "compilation_phase": "build-cfg c: examples/cfg_path_example/c-src/pathanalyzer.c",
  "command": "build-cfg c: examples/cfg_path_example/c-src/pathanalyzer.c",
  "environment": "",
  "toolchain_version": "",
  "timestamp": 1700000000,
  "source_hashes": {
    "examples/cfg_path_example/c-src/pathanalyzer.c": "abcd1234ef567890"
  },
  "git_commit": "f0e1d2c3b4a5",
  "dependency_ids": [],
  "tool_dependencies": null
}
```

**对应原始输入**：Executor 执行 `build-cfg c: pathanalyzer.c` 时自动生成。
