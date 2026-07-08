# auni-clang 节点/边 Schema 文档

本文档说明 `auni-clang`（基于 libclang 的 C/C++ 前端）能从每种语法结构解析出哪些信息，
以及这些信息如何被装载到 `GraphFragment`（protobuf，见 `proto/aunic.proto`）和兜底的 JSON 输出中。

## 1. 总体数据流

```
C/C++ 源文件
   │
   ▼  libclang (CXCursor AST)
clang_worker.cpp
   │
   ├──> gRPC:   WorkerMessage{ GraphFragment{ Node[], Edge[] } }
   └──> JSON:   { "nodes": [...], "edges": [...] }   (无 --grpc-port 时使用)
```

- protobuf 字段定义在 [proto/aunic.proto](../proto/aunic.proto)。
- 一个 `Node` 只有三个原生字段：`id`、`node_type`、`attributes: map<string,string>`。
  所有解析得到的位置/类型/文本信息都通过 `attributes` 的键值对表达。
- 一个 `Edge` 的原生字段：`from`、`to`、`relation`、`confidence`、`attributes`。
- 所有行号、列号都是 **0-indexed**（libclang 返回 1-indexed，在 `addInstruction`/`visitTopLevel` 里减 1）。
- **end_column 语义**：由 `clang_getRangeEnd(extent)` 得到的 `end.column` 是"之后一格"（exclusive），
  减 1 后仍为 exclusive。即 `name_end_column` 指向标识符之后的位置，而非最后一个字符。
  这与 auni-java 的 inclusive 语义不同。

### 1.1 gRPC vs JSON 输出差异

| 字段/语义              | gRPC 模式                | JSON 模式                |
|------------------------|--------------------------|--------------------------|
| `variable` 节点        | ✓ 生成                   | ✓ 生成                   |
| `heap_object` 节点     | ✓ 生成                   | ✓ 生成                   |
| `assigns` 边           | ✓ 生成                   | ✓ 生成                   |
| `argument_to` 边       | ✓ 生成                   | ✓ 生成                   |
| `returns_to` 边        | ✓ 生成                   | ✓ 生成                   |
| `defined_at` 边        | ✓ 生成                   | ✓ 生成                   |
| `use` 边               | ✓ 生成                   | ✓ 生成                   |
| `bridge` 边            | ✓ 生成                   | ✓ 生成                   |
| `points_to` 边         | ✓ 生成                   | ✓ 生成                   |
| call 指令              | ✓ 单独生成 `call` kind   | ✓ 同 gRPC（也生成 `call` kind 指令） |
| `start_offset`/`end_offset` | ✗ 不写入             | ✓ 写入                   |
| `branch: "unconditional"` | ✓                       | ✓                        |
| 控制流分支 `branch`    | ✓ `true`/`false`/`unconditional` | ✓ 同 gRPC              |

两种模式现在保持一致，都生成完整的数据流分析边。JSON 模式仅多出 `start_offset`/`end_offset` 字段。

## 2. 节点类型 (node_type)

| node_type       | 来源语法            | id 格式                                  |
|-----------------|---------------------|------------------------------------------|
| `function`      | `CXCursor_FunctionDecl` (有定义) | `name(params):retType`                  |
| `method`        | `CXCursor_CXXMethod`/`Constructor`/`Destructor` | 同上                         |
| `parameter`     | 函数形参            | `<funcSig>#<idx>:<typeName>`             |
| `cfg_entry`     | 每个 CFG 入口虚拟节点 | `<funcSig>__cfg_entry`                   |
| `basic_block`   | CFG 基本块          | `<funcSig>__BB<n>_<hint>`                |
| `instruction`   | 基本块内的指令      | `<funcSig>__i<n>_<kind>`                 |
| `variable`      | 函数体内 `VarDecl`  | `<funcSig>#var:<varName>`                |
| `heap_object`   | C++ `new` 表达式    | `<funcSig>#heap:<newInstrId>`            |

## 3. 节点 attributes 详表

### 3.1 function / method 节点

| attribute           | 类型 | 来源 API                                      | 含义 |
|---------------------|------|------------------------------------------------|------|
| `name`              | str  | `clang_getCursorSpelling`                     | 函数名（例如 `Java_..._add`）|
| `return_type`       | str  | `clang_getCursorResultType` + `getTypeSpelling`| 返回类型字面量 |
| `class`             | str  | `clang_getCursorSemanticParent` 的 spelling   | 仅 method 有；所属类名 |
| `source`            | str  | `getFileFromLocation(cursorLocation)`         | 源文件绝对路径 |
| `start_line`        | str  | `clang_getRangeStart(extent)` → `ExpansionLocation` | 函数体起始行 (0-indexed) |
| `start_column`      | str  | 同上                                           | 函数体起始列 |
| `end_line`          | str  | `clang_getRangeEnd(extent)` → `ExpansionLocation` | 函数体结束行（exclusive end_column）|
| `end_column`        | str  | 同上                                           | 函数体结束列 |
| `name_start_line`   | str  | `clang_getCursorLocation` → `clang_getSpellingLocation` | 函数名标识符起始行 |
| `name_start_column` | str  | 同上                                           | 函数名起始列 |
| `name_end_line`     | str  | `name_start_line`（函数名不跨行）              | 函数名结束行 |
| `name_end_column`   | str  | `name_start_column + name.size()`              | 函数名结束列 |

### 3.2 parameter 节点

| attribute           | 类型 | 来源 API                                      | 含义 |
|---------------------|------|------------------------------------------------|------|
| `name`              | str  | `clang_Cursor_getArgument` 的 spelling        | 形参名 |
| `source`            | str  | 继承自函数的 `source_file`                     | 源文件 |
| `name_start_line`   | str  | `clang_getCursorSpellingLocation(argCursor)`  | 形参名起始行 |
| `name_start_column` | str  | 同上                                           | 形参名起始列 |
| `name_end_line`     | str  | `name_start_line`                              | 形参名结束行 |
| `name_end_column`   | str  | `name_start_column + argName.size()`           | 形参名结束列 |

### 3.3 cfg_entry / basic_block 节点

| node_type      | attribute  | 来源                          | 含义 |
|----------------|------------|-------------------------------|------|
| `cfg_entry`    | `function` | 函数签名                       | 关联的函数 |
|                | `entry_bb` | `builder.currentBB().id`       | 入口基本块 id |
| `basic_block`  | `label`    | `builder.startBB(hint)` 的 hint | 块标签，如 `entry`/`if_then`/`for_header` |
|                | `function` | 函数签名                       | 所属函数 |

### 3.4 instruction 节点

每条指令对应 `InstructionInfo`，由 `CfgBuilder::addInstruction` 写入。
指令节点本身不再带 `assigned_var`/`call_target` 属性——这些关系改用边表达（见第 5 节）。

| attribute        | 类型 | 来源                                                  | 含义 |
|------------------|------|-------------------------------------------------------|------|
| `kind`           | str  | `addInstruction(kind, ...)` 第 1 参数                  | 指令类型（见下表）|
| `text`           | str  | `cursorText(cursor)`（截断到 200 字符）                | 指令源码文本 |
| `start_line`     | str  | `clang_getRangeStart(extent)` → ExpansionLocation     | 起始行 (0-indexed) |
| `start_column`   | str  | 同上                                                   | 起始列 |
| `end_line`       | str  | `clang_getRangeEnd(extent)` → ExpansionLocation       | 结束行 |
| `end_column`     | str  | 同上                                                   | 结束列 |
| `new_type`       | str  | C++ `new` 表达式的类型（如 `Foo`）                    | 仅 `new` 指令有 |

> 注：JSON 兜底输出额外包含 `start_offset`/`end_offset` 字段（字节偏移）；gRPC 输出不包含。
>
> 原有的 `assigned_var`/`call_target` 属性已被移除，改用 `assigns`/`calls` 边表达。

### 3.5 variable 节点

变量节点不再带 `function` 属性，改用 `defined_at` 边连到定义它的指令。

| attribute        | 类型 | 来源                                                | 含义 |
|------------------|------|-----------------------------------------------------|------|
| `name`           | str  | `clang_getCursorSpelling(varDecl)`                  | 变量名 |
| `var_type`       | str  | `clang_getCursorType(varDecl)` → `getTypeSpelling`  | 变量类型 |
| `start_line`     | str  | `clang_getCursorLocation` → `ExpansionLocation`     | 变量名起始行 |
| `start_column`   | str  | 同上                                                | 变量名起始列 |
| `end_line`       | str  | `clang_getRangeEnd(nameExtent)`                     | 变量名结束行（exclusive）|
| `end_column`     | str  | 同上                                                | 变量名结束列 |

> 变量节点由 `buildCfgForFunction` 的预扫描遍历产生：递归访问函数体所有子节点，
> 收集 `CXCursor_VarDecl`。这能捕获嵌套在 `for`/`if`/复合语句中的声明。

### 3.6 heap_object 节点

C++ `new` 表达式产生的内存物件节点，用于指针分析（points-to analysis）。

| attribute    | 类型 | 来源                                                | 含义 |
|--------------|------|-----------------------------------------------------|------|
| `heap_type`  | str  | `new` 表达式的类型（如 `Foo`）                       | 内存物件类型 |
| `line`       | str  | `new` 表达式的起始行                                 | 内存物件所在行 |
| `column`     | str  | `new` 表达式的起始列                                 | 内存物件所在列 |

> 每条 `new` 指令会生成一个对应的 `heap_object` 节点，并通过 `points_to` 边连接。

## 4. 指令 kind 取值与对应语句

| kind         | C/C++ 语法                                | 处理函数               |
|--------------|-------------------------------------------|------------------------|
| `assign`     | `DeclStmt` 中的 `VarDecl`；`BinaryOperator` (`x = ...`) | `buildCfgForDeclStmt`、`buildCfgForExprStmt` |
| `call`       | `CXCursor_CallExpr`                       | `buildCfgForCallExpr`  |
| `new`        | C++ `CXCursor_CXXNewExpr`                 | `buildCfgForDeclStmt`（识别 new 表达式作为初始化器） |
| `return`     | `CXCursor_ReturnStmt`                     | `buildCfgForReturnStmt` |
| `condition`  | `if`/`while`/`do`/`for` 的条件表达式      | 各控制流处理函数        |
| `other`      | 其他无法分类的语句                         | `buildCfgForStmt` 默认分支 |

## 5. 边 (Edge) 类型

所有边的 `confidence` 取 `accurate`（结构上必然）或 `may`（启发式）。

| relation        | from → to                       | confidence | 触发条件 |
|-----------------|---------------------------------|------------|----------|
| `contains`      | function → cfg_entry            | accurate   | 总是生成 |
| `contains`      | cfg_entry → basic_block         | accurate   | 总是生成 |
| `contains`      | basic_block → instruction       | accurate   | 总是生成 |
| `parameter_to`  | function → parameter            | accurate   | 每个形参生成一条 |
| `calls`         | function → callee               | may        | `CallCollector` 收集到的调用 |
| `calls`         | instruction(call) → callee      | may        | `call` 指令生成 |
| `assigns`       | instruction(assign) → variable  | accurate   | `assign` 指令的 `assigned_var` 非空（内部字段，不作为节点属性）|
| `argument_to`   | variable → callee's parameter   | may        | `call` 指令的某实参是简单标识符 |
| `returns_to`    | callee → variable               | may        | `assign` 指令的文本含 `()`，且同 BB 内前一条是 `call` 指令 |
| `defined_at`    | variable → instruction          | accurate   | 变量节点的 `defining_instr_id` 指向其声明/赋值指令 |
| `use`           | variable → instruction          | accurate   | 变量在指令中被引用（由 `extractVarRefs` 收集）|
| `bridge`        | variable → instruction(new)     | accurate   | `assign` 指令的 RHS 含 `new` 表达式；连到对应的 `new` 指令 |
| `points_to`     | instruction(new) → heap_object  | accurate   | 每个 `new` 指令指向一个 heap_object 节点 |
| `control_flow`  | basic_block → basic_block       | accurate   | 块终止符为 `jump`/`branch` |
| `jni_bridge`    | method(java native) → function  | accurate   | 编排器层根据 `is_native` 属性生成（不在 worker 里）|

### 5.1 control_flow 边的 attributes

| attribute  | 取值                              | 含义 |
|------------|-----------------------------------|------|
| `branch`   | `unconditional`/`true`/`false`   | 跳转类型 |
| `condition`| 条件表达式文本                      | 仅 `branch` 有 |

## 6. 语句解析示例

### 6.1 变量声明 + 初始化

源码：
```c
int sum = add(10, 20);
```

生成的节点/边（注意：变量节点不再带 `function` 属性，新增 `defined_at`/`use` 边）：
```
nodes:
  { id: "<sig>#var:sum", node_type: "variable",
    attributes: { name: "sum", var_type: "int",
                  start_line: ..., start_column: ...,
                  end_line: ..., end_column: ... } }
  { id: "<sig>__i0_call", node_type: "instruction",
    attributes: { kind: "call", text: "add(10, 20)",
                  start_line: ..., end_line: ..., ... } }
  { id: "<sig>__i1_assign", node_type: "instruction",
    attributes: { kind: "assign", text: "int sum = add(10, 20)", ... } }

edges:
  { from: "<sig>#var:sum", to: "<sig>__i1_assign",
    relation: "defined_at", confidence: "accurate" }       // 变量 → 定义指令
  { from: "<sig>__i1_assign", to: "<sig>#var:sum",
    relation: "assigns", confidence: "accurate" }          // 指令 → 被赋值的变量
  { from: "add(int,int):int", to: "<sig>#var:sum",
    relation: "returns_to", confidence: "may" }            // 被调函数 → 变量
  { from: "<sig>__i0_call", to: "add(int,int):int",
    relation: "calls", confidence: "may" }                 // 调用指令 → 被调函数
```

### 6.2 调用语句

源码：
```c
printf("result = %d\n", sum);
```

生成的边（假设 `sum` 是本函数局部变量，`printf` 参数未知）：
```
nodes:
  { id: "<sig>__i0_call", node_type: "instruction",
    attributes: { kind: "call", text: "printf(...)", ... } }

edges:
  { from: "<sig>__i0_call", to: "printf(?,?)",
    relation: "calls", confidence: "may" }
  // 注意：call_target 含 "?"（未知签名）时跳过 argument_to 边
  { from: "<sig>#var:sum", to: "<sig>__i0_call",
    relation: "use", confidence: "accurate" }              // sum 被本指令使用
```

### 6.2a C++ new 表达式

源码：
```cpp
Foo* f = new Foo();
```

生成的节点/边：
```
nodes:
  { id: "<sig>#var:f", node_type: "variable",
    attributes: { name: "f", var_type: "Foo *", ... } }
  { id: "<sig>__i0_new", node_type: "instruction",
    attributes: { kind: "new", text: "new Foo()", new_type: "Foo", ... } }
  { id: "<sig>__i1_assign", node_type: "instruction",
    attributes: { kind: "assign", text: "Foo *f = new Foo()", ... } }
  { id: "<sig>#heap:<sig>__i0_new", node_type: "heap_object",
    attributes: { heap_type: "Foo", line: ..., column: ... } }

edges:
  { from: "<sig>#var:f",   to: "<sig>__i1_assign",
    relation: "defined_at", confidence: "accurate" }
  { from: "<sig>__i1_assign", to: "<sig>#var:f",
    relation: "assigns", confidence: "accurate" }
  { from: "<sig>#var:f",   to: "<sig>__i0_new",
    relation: "bridge", confidence: "accurate" }           // 变量 → new 指令
  { from: "<sig>__i0_new", to: "<sig>#heap:<sig>__i0_new",
    relation: "points_to", confidence: "accurate" }        // new 指令 → 内存物件
```

### 6.3 if 语句

源码：
```c
if (x > 0) {
    y = 1;
} else {
    y = 2;
}
```

生成的 BB 结构：
```
BB0_entry
  └─[branch cond="x > 0"]─→ BB1_if_then
                          └→ BB2_if_else
BB1_if_then  (assign y=1) └─[jump]─→ BB3_if_merge
BB2_if_else  (assign y=2) └─[jump]─→ BB3_if_merge
BB3_if_merge
```

边：
```
{ from: BB0, to: BB1, relation: "control_flow",
  attributes: { branch: "true",  condition: "x > 0" } }
{ from: BB0, to: BB2, relation: "control_flow",
  attributes: { branch: "false", condition: "x > 0" } }
{ from: BB1, to: BB3, relation: "control_flow",
  attributes: { branch: "unconditional" } }
{ from: BB2, to: BB3, relation: "control_flow",
  attributes: { branch: "unconditional" } }
```

### 6.4 for 语句

源码：
```c
for (int i = 0; i < n; i++) {
    sum += arr[i];
}
```

BB 结构：`entry → for_header → for_body → for_update → for_header (loop)`，`for_header → for_exit` (退出)。
初始化 `int i = 0` 通过 `buildCfgForDeclStmt` 产生 `assign` 指令和 `variable` 节点 `#var:i`。
循环条件 `i < n` 产生 `condition` 指令。
增量 `i++` 在 `for_update` 块中作为 `other` 或 `assign` 指令。

### 6.5 return 语句

源码：
```c
return sum;
```

生成 `return` 指令，并设置当前 BB 的 terminator 为 `return`，然后开始一个 `after_return` 块。
若 return 表达式含调用（如 `return add(a, b);`），会先在当前 BB 生成 `call` 指令。

## 7. JSON 兜底输出

当 `clang_worker` 不通过 gRPC 而是直接输出 JSON 时（无 `--grpc-port` 参数），
输出格式如下。现在 JSON 模式与 gRPC 模式保持一致，都包含 `variable`/`heap_object` 节点
和 `assigns`/`argument_to`/`returns_to`/`defined_at`/`use`/`bridge`/`points_to` 边。
JSON 模式仅多出 `start_offset`/`end_offset` 字段。完整字段对应关系见 [test/schema_test.py](test/schema_test.py)。

```json
{
  "nodes": [
    { "id": "add(int,int):int", "type": "function",
      "name": "add", "return_type": "int",
      "source_file": "/abs/path/nativecalc.c",
      "start_line": 1, "start_column": 1,
      "end_line": 3, "end_column": 1,
      "name_start_line": 1, "name_start_column": 5,
      "name_end_line": 1, "name_end_column": 8 },
    { "id": "add(int,int):int#0:int", "type": "parameter", "name": "a" },
    { "id": "add(int,int):int#1:int", "type": "parameter", "name": "b" },
    { "id": "add(int,int):int__cfg_entry", "type": "cfg_entry",
      "function": "add(int,int):int", "entry_bb": "add(int,int):int__BB0_entry" },
    { "id": "add(int,int):int__BB0_entry", "type": "basic_block",
      "label": "entry", "function": "add(int,int):int" },
    { "id": "add(int,int):int__i0_return", "type": "instruction",
      "kind": "return", "text": "return a + b;",
      "start_line": 2, "start_column": 4, "start_offset": 56,
      "end_line": 2, "end_column": 17, "end_offset": 69 },
    { "id": "add(int,int):int#var:tmp", "type": "variable",
      "name": "tmp", "var_type": "int",
      "start_line": 2, "start_column": 8,
      "end_line": 2, "end_column": 11 }
  ],
  "edges": [
    { "from": "add(int,int):int", "to": "add(int,int):int__cfg_entry",
      "relation": "contains", "confidence": "accurate" },
    { "from": "add(int,int):int", "to": "add(int,int):int#0:int",
      "relation": "parameter_to", "confidence": "accurate" },
    { "from": "add(int,int):int#var:tmp", "to": "add(int,int):int__i1_assign",
      "relation": "defined_at", "confidence": "accurate" },
    { "from": "add(int,int):int__i1_assign", "to": "add(int,int):int#var:tmp",
      "relation": "assigns", "confidence": "accurate" },
    { "from": "add(int,int):int#var:tmp", "to": "add(int,int):int__i0_return",
      "relation": "use", "confidence": "accurate" }
  ]
}
```

## 8. 限制与已知问题

1. **宏展开**：所有位置使用 `clang_getExpansionLocation`，宏展开后的代码会映射到展开点。
2. **模板**：C++ 模板实例化可能产生多个 `CXXMethod` 节点，但 `isInMainFile` 过滤会排除大部分。
3. **变量节点 vs 指令**：变量节点记录声明位置（start/end line/column）和定义指令（`defined_at` 边）；
   每次赋值由 `assign` 指令和 `assigns` 边表达；变量在指令中的引用由 `use` 边表达。
4. **argument_to 的形参类型缺失**：worker 不知道被调用方的形参类型，id 用 `<calleeSig>#<idx>` 不带类型，
   编排器负责解析。
5. **嵌套调用**：`extractNestedCalls` 递归收集表达式中的所有 `CallExpr`，但参数桥接只针对最外层调用的直接实参。
6. **C++ new 表达式**：仅在 `DeclStmt` 中作为初始化器时识别为 `new` 指令；裸 `new` 表达式（如 `new Foo();` 作为表达式语句）目前归为 `other`。
7. **use 边覆盖范围**：`extractVarRefs` 仅从赋值指令的 RHS 表达式收集变量引用；`call`/`return`/`condition` 等其他指令的变量引用暂未覆盖。
