# auni-java 节点/边 Schema 文档

本文档说明 `auni-java`（基于 JavaParser 的 Java 前端）能从每种语法结构解析出哪些信息，
以及这些信息如何被装载到 `GraphFragment`（protobuf，见 `proto/aunic.proto`）和兜底的 JSON 输出中。

## 1. 总体数据流

```
.java 源文件
   │
   ▼  JavaParser (AST)
JavaCfgWorker.java
   │
   ├──> gRPC:   WorkerMessage{ GraphFragment{ Node[], Edge[] } }
   └──> JSON:   { "nodes": [...], "edges": [...] }   (无 --grpc-port 时使用)
```

- protobuf 字段定义在 [proto/aunic.proto](../proto/aunic.proto)。
- `Node` 原生字段：`id`、`node_type`、`attributes: map<string,string>`。
- `Edge` 原生字段：`from`、`to`、`relation`、`confidence`、`attributes`。
- 所有行号、列号都是 **0-indexed**（JavaParser 返回 1-indexed，在 `addInstruction`/`parseCompilationUnit` 中减 1）。
- **end_column 语义**：JavaParser 的 `end.column` 是最后一个字符的位置（包含），减 1 后仍为包含。
  即 `name_end_column` 指向标识符最后一个字符，而非"之后一格"。这与 auni-clang 的 exclusive 语义不同。

## 2. 节点类型 (node_type)

| node_type       | 来源语法                          | id 格式                                  |
|-----------------|-----------------------------------|------------------------------------------|
| `method`        | `MethodDeclaration`               | `<fullClass>.<name>(<params>):<retType>` |
| `parameter`     | 方法形参                          | `<methodSig>#<idx>:<typeName>`           |
| `cfg_entry`     | 每个 CFG 入口虚拟节点             | `<methodSig>__cfg_entry`                 |
| `basic_block`   | CFG 基本块                        | `<methodSig>__BB<n>_<hint>`              |
| `instruction`   | 基本块内的指令                    | `<methodSig>__i<n>_<kind>`               |
| `variable`      | 方法内 `VariableDeclarationExpr`  | `<methodSig>#var:<varName>`              |

> `fullClass` 包含包名，例如 `com.example.jni.NativeCalculator`。

## 3. 节点 attributes 详表

### 3.1 method 节点

| attribute           | 类型 | 来源 API                                          | 含义 |
|---------------------|------|---------------------------------------------------|------|
| `name`              | str  | `method.getNameAsString()`                        | 方法名（例如 `add`）|
| `return_type`       | str  | `method.getType().asString()`                     | 返回类型字面量 |
| `class`             | str  | `ClassOrInterfaceDeclaration.getNameAsString()`   | 所属类名（不含包）|
| `source`            | str  | 源文件路径（main 参数）                            | 源文件绝对路径 |
| `start_line`        | str  | `method.getRange().begin.line - 1`                | 方法声明起始行 (0-indexed) |
| `start_column`      | str  | 同上 column                                       | 方法声明起始列 |
| `end_line`          | str  | `method.getRange().end.line - 1`                  | 方法声明结束行（含方法体最后一行，inclusive）|
| `end_column`        | str  | 同上 column                                       | 方法声明结束列（inclusive）|
| `name_start_line`   | str  | `method.getName().getRange().begin.line - 1`      | 方法名标识符起始行 |
| `name_start_column` | str  | 同上 column                                       | 方法名起始列 |
| `name_end_line`     | str  | `method.getName().getRange().end.line - 1`        | 方法名结束行 |
| `name_end_column`   | str  | 同上 column                                       | 方法名结束列 |
| `is_native`         | str  | `method.isNative()` → "true"                      | 仅 native 方法有 |

> 方法名 span 使用 `method.getName()`（`SimpleName` 节点），其 range 只覆盖标识符本身，
> 不包含返回类型、参数列表或方法体。这是为了 LSP hover 时只在用户悬浮在方法名上才触发。
> `start_line`/`end_line` 给出整个方法声明的范围（含返回类型、参数列表和方法体）。

### 3.2 parameter 节点

| attribute           | 类型 | 来源 API                                          | 含义 |
|---------------------|------|---------------------------------------------------|------|
| `name`              | str  | `p.getNameAsString()`                             | 形参名 |
| `source`            | str  | 继承自方法的 `sourceFile`                          | 源文件 |
| `name_start_line`   | str  | `p.getRange().begin.line - 1`                     | 形参名起始行 |
| `name_start_column` | str  | 同上 column                                       | 形参名起始列 |
| `name_end_line`     | str  | `p.getRange().end.line - 1`                       | 形参名结束行 |
| `name_end_column`   | str  | 同上 column                                       | 形参名结束列 |

> 注：JavaParser 的 `Parameter.getRange()` 覆盖整个参数声明（含类型），
> 当前代码用 begin 作为 name span 起点。这是已知的精度损失（见第 8 节）。

### 3.3 cfg_entry / basic_block 节点

| node_type      | attribute  | 来源                          | 含义 |
|----------------|------------|-------------------------------|------|
| `cfg_entry`    | `function` | 方法签名                       | 关联的方法 |
|                | `entry_bb` | `builder.currentBB().id`       | 入口基本块 id |
| `basic_block`  | `label`    | `builder.startBB(hint)` 的 hint | 块标签，如 `entry`/`if_then`/`while_header` |
|                | `function` | 方法签名                       | 所属方法 |

### 3.4 instruction 节点

每条指令对应 `InstructionInfo`，由 `CfgBuilder.addInstruction` 写入。
指令节点本身不再带 `assigned_var`/`call_target` 属性——这些关系改用边表达（见第 5 节）。

| attribute        | 类型 | 来源                                                  | 含义 |
|------------------|------|-------------------------------------------------------|------|
| `kind`           | str  | `addInstruction(kind, ...)` 第 1 参数                  | 指令类型（见下表）|
| `text`           | str  | `stmt.toString().trim()`（截断到 200 字符）            | 指令源码文本 |
| `start_line`     | str  | `node.getRange().begin.line - 1`                      | 起始行 (0-indexed) |
| `start_column`   | str  | 同上 column                                           | 起始列 |
| `end_line`       | str  | `node.getRange().end.line - 1`                        | 结束行 |
| `end_column`     | str  | 同上 column                                           | 结束列 |
| `new_type`       | str  | `ObjectCreationExpr` 的类型（如 `Foo`）               | 仅 `new` 指令有 |

> 原有的 `assigned_var`/`call_target` 属性已被移除，改用 `assigns`/`calls` 边表达。
> `call_target` 解析规则（用于内部 `calls` 边）：若方法名在当前类的 `localMethodSigs` 中，替换为完整签名；
> 否则用 `name(?,?,...)` 形式（`?` 表示参数类型未知）。

### 3.5 variable 节点

变量节点不再带 `function` 属性，改用 `defined_at` 边连到定义它的指令。

| attribute        | 类型 | 来源                                                | 含义 |
|------------------|------|-----------------------------------------------------|------|
| `name`           | str  | `var.getNameAsString()`                             | 变量名 |
| `var_type`       | str  | `var.getType().asString()`                          | 变量类型 |
| `start_line`     | str  | `var.getName().getRange().begin.line - 1`           | 变量名起始行 |
| `start_column`   | str  | 同上 column                                         | 变量名起始列 |
| `end_line`       | str  | `var.getName().getRange().end.line - 1`             | 变量名结束行（inclusive）|
| `end_column`     | str  | 同上 column                                         | 变量名结束列（inclusive）|

> 变量节点在 `processVarDecl` 中收集：遍历 `VariableDeclarationExpr` 的每个变量声明，
> 加入 `info.localVars`。注意：`for` 循环的初始化变量也会通过 `processVarDecl` 收集。
> 变量名 span 使用 `var.getName().getRange()`（仅 `SimpleName` 节点），不包含类型声明。

### 3.6 heap_object 节点

Java `new` 表达式产生的内存物件节点，用于指针分析（points-to analysis）。

| attribute    | 类型 | 来源                                                | 含义 |
|--------------|------|-----------------------------------------------------|------|
| `heap_type`  | str  | `ObjectCreationExpr.getTypeAsString()`              | 内存物件类型（如 `Foo`）|
| `line`       | str  | `ObjectCreationExpr.getRange().begin.line - 1`      | 内存物件所在行 |
| `column`     | str  | 同上 column                                         | 内存物件所在列 |

> 每条 `new` 指令会生成一个对应的 `heap_object` 节点，并通过 `points_to` 边连接。

## 4. 指令 kind 取值与对应语句

| kind         | Java 语法                                      | 处理函数               |
|--------------|-----------------------------------------------|------------------------|
| `assign`     | `AssignExpr` (`x = ...`)；`VariableDeclarationExpr` (`int x = ...`) | `processExpressionStmt`、`processVarDecl` |
| `call`       | `MethodCallExpr`                              | `processExpressionStmt`、`extractNestedCalls` |
| `new`        | `ObjectCreationExpr` (`new Foo()`)            | `processVarDecl`（识别 new 表达式作为初始化器） |
| `return`     | `ReturnStmt`                                  | `processReturnStmt` |
| `condition`  | `if`/`while`/`do`/`for` 的条件表达式           | 各控制流处理函数        |
| `other`      | 其他无法分类的语句                             | `processStatement` 默认分支 |

### 4.1 表达式语句的分支

`processExpressionStmt` 按 AST 节点类型分发：

| AST 节点                     | 处理                                              |
|------------------------------|---------------------------------------------------|
| `MethodCallExpr`             | 先 `extractNestedCalls(arg)` 处理参数中的嵌套调用，然后生成 `call` 指令 |
| `AssignExpr`                 | 先 `extractNestedCalls(value)` 处理 RHS，然后生成 `assign` 指令 |
| `VariableDeclarationExpr`    | 调用 `processVarDecl`，每个变量生成一条 `assign` 指令 |
| 其他                         | `extractNestedCalls` 后生成 `other` 指令          |

## 5. 边 (Edge) 类型

| relation        | from → to                       | confidence | 触发条件 |
|-----------------|---------------------------------|------------|----------|
| `contains`      | method → cfg_entry              | accurate   | 总是生成 |
| `contains`      | cfg_entry → basic_block         | accurate   | 总是生成 |
| `contains`      | basic_block → instruction       | accurate   | 总是生成 |
| `parameter_to`  | method → parameter              | accurate   | 每个形参生成一条 |
| `calls`         | method → callee                 | may        | `extractMethodCalls` 收集到的调用 |
| `calls`         | instruction(call) → callee      | may        | `call` 指令生成 |
| `assigns`       | instruction(assign) → variable  | accurate   | `assign` 指令的 `assignedVar` 非空（内部字段，不作为节点属性）|
| `argument_to`   | variable → callee's parameter   | may        | `call` 指令的某实参是简单标识符 |
| `returns_to`    | callee → variable               | may        | `assign` 指令的文本含 `()`，且同 BB 内前一条是 `call` 指令 |
| `defined_at`    | variable → instruction          | accurate   | 变量节点的 `definingInstrId` 指向其声明/赋值指令 |
| `use`           | variable → instruction          | accurate   | 变量在指令中被引用（由 `extractUsedVars` 收集）|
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

### 6.1 变量声明 + 初始化（含方法调用）

源码：
```java
int sum = add(10, 20);
```

处理流程：
1. `processVarDecl` 遍历 `VariableDeclarationExpr`
2. 对每个变量，先 `extractNestedCalls(initializer)` — 这里会生成 `call` 指令
3. 添加变量到 `info.localVars`，生成 `variable` 节点（含 name span）
4. 生成 `assign` 指令，`assignedVar = "sum"`（内部字段，不作为节点属性）
5. 通过 `extractUsedVars` 收集 RHS 中的变量引用（这里无变量引用，只有字面量）

生成的节点/边（注意：变量节点不再带 `function` 属性，新增 `defined_at`/`use` 边）：
```
nodes:
  { id: "<sig>#var:sum", node_type: "variable",
    attributes: { name: "sum", var_type: "int",
                  start_line: ..., start_column: ...,
                  end_line: ..., end_column: ... } }
  { id: "<sig>__i0_call", node_type: "instruction",
    attributes: { kind: "call", text: "add(10, 20)", ... } }
  { id: "<sig>__i1_assign", node_type: "instruction",
    attributes: { kind: "assign", text: "sum = add(10, 20)", ... } }

edges:
  { from: "<sig>#var:sum", to: "<sig>__i1_assign",
    relation: "defined_at", confidence: "accurate" }       // 变量 → 定义指令
  { from: "<sig>__i1_assign", to: "<sig>#var:sum",
    relation: "assigns", confidence: "accurate" }          // 指令 → 被赋值的变量
  { from: "com.example.C.add(int,int):int", to: "<sig>#var:sum",
    relation: "returns_to", confidence: "may" }            // 被调函数 → 变量
  { from: "<sig>__i0_call", to: "com.example.C.add(int,int):int",
    relation: "calls", confidence: "may" }                 // 调用指令 → 被调函数
```

### 6.2 简单赋值 + new 表达式

源码：
```java
Foo f = new Foo();
```

处理流程：
1. `processVarDecl` 识别 RHS 是 `ObjectCreationExpr`，生成 `new` 指令
2. 添加变量到 `info.localVars`，生成 `variable` 节点
3. 生成 `assign` 指令；在 `g_newInstrForAssign` 中记录 assign → new 的关联
4. 生成 `heap_object` 节点

生成的节点/边：
```
nodes:
  { id: "<sig>#var:f", node_type: "variable",
    attributes: { name: "f", var_type: "Foo", ... } }
  { id: "<sig>__i0_new", node_type: "instruction",
    attributes: { kind: "new", text: "new Foo()", new_type: "Foo", ... } }
  { id: "<sig>__i1_assign", node_type: "instruction",
    attributes: { kind: "assign", text: "f = new Foo()", ... } }
  { id: "<sig>#heap:<sig>__i0_new", node_type: "heap_object",
    attributes: { heap_type: "Foo", line: ..., column: ... } }

edges:
  { from: "<sig>#var:f", to: "<sig>__i1_assign",
    relation: "defined_at", confidence: "accurate" }
  { from: "<sig>__i1_assign", to: "<sig>#var:f",
    relation: "assigns", confidence: "accurate" }
  { from: "<sig>#var:f", to: "<sig>__i0_new",
    relation: "bridge", confidence: "accurate" }           // 变量 → new 指令
  { from: "<sig>__i0_new", to: "<sig>#heap:<sig>__i0_new",
    relation: "points_to", confidence: "accurate" }        // new 指令 → 内存物件
  // 无 returns_to 边，因为 RHS 不含方法调用
```

### 6.3 方法调用作为语句

源码：
```java
System.out.println(sum);
```

处理流程：
1. `processExpressionStmt` 识别 `MethodCallExpr`
2. 对每个参数 `extractNestedCalls(arg)` — 这里 `sum` 不是调用，无嵌套
3. 生成 `call` 指令，`callTarget = "println(?)"`（不在本地方法表中）
4. 通过 `extractUsedVars` 收集 `sum` 作为变量引用

生成的边：
```
edges:
  { from: "<sig>__i0_call", to: "println(?)",
    relation: "calls", confidence: "may" }
  // 无 argument_to 边，因为 callTarget 含 "?"（未知目标）
  { from: "<sig>#var:sum", to: "<sig>__i0_call",
    relation: "use", confidence: "accurate" }              // sum 被本指令使用
```

### 6.4 if 语句

源码：
```java
if (x > 0) {
    y = 1;
} else {
    y = 2;
}
```

生成的 BB 结构：
```
BB0_entry
  └─[condition: "x > 0"]─→ BB1_if_then ─[jump]─→ BB3_if_merge
                         └→ BB2_if_else ─[jump]─┘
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

### 6.5 for 语句

源码：
```java
for (int i = 0; i < n; i++) {
    sum += arr[i];
}
```

BB 结构：`entry → for_header → for_body → for_update → for_header (loop)`，`for_header → for_exit` (退出)。
- 初始化 `int i = 0` 通过 `processVarDecl` 产生 `assign` 指令和 `variable` 节点 `#var:i`。
- 循环条件 `i < n` 在 `for_header` 中产生 `condition` 指令。
- 增量 `i++` 在 `for_update` 中作为 `other` 指令。

### 6.6 return 语句

源码：
```java
return a + b;
```

生成 `return` 指令，并设置当前 BB 的 terminator 为 `return`，然后开始一个 `after_return` 块。
若 return 表达式含调用（如 `return add(a, b);`），会先在当前 BB 生成 `call` 指令。

## 7. JSON 兜底输出

当 `JavaCfgWorker` 不通过 gRPC 而是直接输出 JSON 时（无 `--grpc-port` 参数），
输出格式如下。现在 JSON 模式与 gRPC 模式保持一致，都包含 `variable`/`heap_object` 节点
和 `assigns`/`argument_to`/`returns_to`/`defined_at`/`use`/`bridge`/`points_to` 边。

```json
{
  "nodes": [
    { "id": "com.example.C.add(int,int):int", "type": "method",
      "name": "add", "return_type": "int", "class": "C",
      "source_file": "/abs/path/Calculator.java",
      "start_line": 3, "start_column": 4,
      "end_line": 5, "end_column": 5,
      "name_start_line": 3, "name_start_column": 15,
      "name_end_line": 3, "name_end_column": 18 },
    { "id": "com.example.C.add(int,int):int#0:int", "type": "parameter", "name": "a" },
    { "id": "com.example.C.add(int,int):int#1:int", "type": "parameter", "name": "b" },
    { "id": "com.example.C.add(int,int):int__cfg_entry", "type": "cfg_entry",
      "function": "com.example.C.add(int,int):int",
      "entry_bb": "com.example.C.add(int,int):int__BB0_entry" },
    { "id": "com.example.C.add(int,int):int__BB0_entry", "type": "basic_block",
      "label": "entry", "function": "com.example.C.add(int,int):int" },
    { "id": "com.example.C.add(int,int):int__i0_return", "type": "instruction",
      "kind": "return", "text": "return a + b;",
      "start_line": 4, "start_column": 4,
      "end_line": 4, "end_column": 17 }
  ],
  "edges": [
    { "from": "com.example.C.add(int,int):int",
      "to": "com.example.C.add(int,int):int__cfg_entry",
      "relation": "contains", "confidence": "accurate" },
    { "from": "com.example.C.add(int,int):int",
      "to": "com.example.C.add(int,int):int#0:int",
      "relation": "parameter_to", "confidence": "accurate" }
  ]
}
```

## 8. 限制与已知问题

1. **参数 name span 精度**：`Parameter.getRange()` 覆盖整个参数声明（如 `int a`），
   而非仅参数名 `a`。LSP hover 在类型部分也会触发。计划改用 `parameter.getName().getRange()`。
2. **复杂表达式赋值**：`this.x = ...` 或 `arr[i] = ...` 不会记录 `assignedVar`，
   因为 `AssignExpr.getTarget()` 不是 `NameExpr`。
3. **注解**：方法上的注解（如 `@Override`）会解析到 `annotations` JSON 数组，但 gRPC 模式下未导出为 attributes。
4. **嵌套类**：`parseCompilationUnit` 只处理顶层 `ClassOrInterfaceDeclaration`，嵌套类的方法也会被
   `findAll` 收集，但 `className` 可能不包含外层类名。
5. **变量节点 vs 指令**：变量节点记录声明位置（start/end line/column）和定义指令（`defined_at` 边）；
   每次赋值由 `assign` 指令和 `assigns` 边表达；变量在指令中的引用由 `use` 边表达。
6. **argument_to 的形参类型缺失**：worker 不知道被调用方的形参类型，id 用 `<calleeSig>#<idx>` 不带类型，
   编排器负责解析。
7. **`localMethodSigs` 范围**：只在当前类的 `ClassOrInterfaceDeclaration` 内查找方法签名，
   跨类调用会变成 `name(?,...)` 形式。
8. **`callTarget` 与 `func.calls` 格式不一致**：`processExpressionStmt` 生成的 instruction
   的 `callTarget` 对于未知方法只是方法名（如 `println`），而 `extractMethodCalls` 填充的
   `func.calls` 列表使用 `name(?)` 格式（如 `println(?)`）。这是已知的不一致。
9. **Java new 表达式**：仅在 `VariableDeclarationExpr` 中作为初始化器时识别为 `new` 指令；
   裸 `new` 表达式（如 `new Foo();` 作为表达式语句，或 `obj = new Foo();` 赋值）目前归为 `other`。
10. **use 边覆盖范围**：`extractUsedVars` 从 `MethodCallExpr` 的参数和 `AssignExpr` 的 value 中收集
    变量引用；`return`/`condition` 等其他指令的变量引用暂未覆盖。
