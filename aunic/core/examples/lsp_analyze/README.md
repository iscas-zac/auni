# LSP Cross-Function Analyzer

跨函数别名分析器，能够识别Rust代码中的变量别名关系，并自动内联只被调用一次的函数。

## 功能特性

### 1. 别名分析
- 检测变量别名关系（如 `let y = x;`）
- 跟踪变量赋值链
- 支持跨函数的别名追踪

### 2. 函数内联
- 自动识别只被调用一次的函数
- 将这些函数视为内联函数
- 在分析时展开内联函数的逻辑

### 3. 变量引用高亮
- 光标移到变量上时高亮所有使用处
- 支持跨文件高亮
- 内联函数参数映射高亮

### 4. 支持的语法
- **基础赋值**: `let x = value;`
- **算术表达式**: `+`, `-`, `*`, `/`
- **if控制流**: `if-else` 语句
- **变量重新赋值**: `x = new_value;`

## 项目结构

```
aunic/
├── src/
│   ├── multi_file_analyzer.rs        # 多文件分析核心逻辑
│   ├── cross_function_analyzer.rs    # 单文件分析逻辑
│   └── lib.rs                        # 库导出
├── examples/
│   ├── lsp_analyze_example.rs        # LSP服务器实现
│   └── lsp_analyze/
│       ├── example.rs                # 示例Rust代码
│       └── vscode/                   # VSCode扩展
│           ├── src/extension.ts      # 扩展代码
│           ├── package.json          # 扩展配置
│           └── tsconfig.json         # TypeScript配置
```

## 使用方法

### 1. 编译LSP服务器

```bash
cd /home/zhangchi/auni/auni_pixi/aunic
cargo build --example lsp_analyze_example
```

### 2. 安装VSCode扩展

```bash
cd examples/lsp_analyze/vscode
npm install
npm run compile
```

### 3. 在VSCode中测试

1. 打开VSCode
2. 按 `F5` 启动扩展开发宿主
3. 打开 `examples/lsp_analyze/example.rs`
4. 将鼠标移到变量上，查看高亮效果

## 新功能详解

### 1. 变量引用高亮

当光标移动到变量上时，会自动高亮所有引用位置：
- 当前文件中的所有使用处
- 内联函数中的对应参数
- 跨文件的其他引用（需要先添加文件到上下文）

### 2. 内联函数参数映射

对于只被调用一次的函数，系统会自动进行参数映射：

```rust
fn helper_add(a: i32, b: i32) -> i32 {
    a + b  // 返回参数a
}

fn process_data(x: i32, y: i32) -> i32 {
    let result = helper_add(x, y);  // x映射到a，y映射到b
    result
}
```

当选中 `x` 时，会同时高亮：
- `process_data` 中的所有 `x`
- `helper_add` 中的参数 `a`（因为 `x` 映射到 `a`）
- `result`（如果函数返回 `a`，则 `result` 也是 `x` 的别名）

### 3. 添加文件到分析上下文

通过代码动作添加其他文件到分析上下文：

1. 右键点击编辑器
2. 选择 "Add File to Analysis Context"
3. 该文件将被添加到分析上下文中
4. 后续的分析将包含该文件的内容

### 4. 获取内联候选

查看哪些函数可以被内联：

1. 右键点击编辑器
2. 选择 "Get Inline Candidates"
3. 系统会显示所有只被调用一次的函数

### 5. 跨文件分析

执行跨文件分析：

1. 右键点击编辑器
2. 选择 "Analyze Cross-File"
3. 系统会分析所有已添加到上下文的文件

## 示例代码分析

### 示例代码 (example.rs)

```rust
fn helper_add(a: i32, b: i32) -> i32 {
    a + b
}

fn process_data(value: i32) -> i32 {
    let x = value;      // x 是 value 的别名
    let y = x;          // y 是 x 的别名
    let result = helper_add(x, y);  // helper_add 被内联
    result
}
```

### 分析结果

当光标移到 `let y = x;` 这一行时：
- 高亮 `x` 的所有引用
- 高亮 `y` 的所有引用
- 如果 `helper_add` 返回 `a`，则高亮 `result`

## API使用

### Rust API

```rust
use aunic::MultiFileAnalyzer;

let mut analyzer = MultiFileAnalyzer::new();

// 添加文件
analyzer.add_file("file:///path/to/file.rs".to_string(), source_code.to_string());

// 获取引用
let refs = analyzer.get_references("file:///path/to/file.rs", 10, 5);

// 获取内联候选
let candidates = analyzer.get_inline_candidates();
```

### LSP命令

#### addFileToContext
添加文件到分析上下文

```json
{
  "uri": "file:///path/to/file.rs"
}
```

返回：
```json
{
  "success": true,
  "message": "Added file:///path/to/file.rs to analysis context"
}
```

#### getInlineCandidates
获取所有可以被内联的函数

返回：
```json
{
  "candidates": ["helper_add", "helper_multiply"]
}
```

#### analyzeCrossFile
执行跨文件分析

返回：
```json
{
  "inlineCandidates": ["helper_add"],
  "message": "Found 1 inline candidates"
}
```

## 实现原理

### 1. 多文件上下文管理
- 使用 `MultiFileAnalyzer` 管理多个文件
- 每个文件独立分析，但共享内联候选信息
- 支持动态添加和移除文件

### 2. 变量引用追踪
- 使用访问者模式遍历AST
- 记录每个变量的定义位置和所有引用位置
- 对于函数调用，记录参数映射关系

### 3. 内联函数识别
- 统计每个函数被调用的次数
- 只被调用一次的函数标记为内联候选
- 在引用追踪时自动展开内联函数

### 4. 参数映射
- 对于内联函数，建立调用参数与函数参数的映射
- 如果函数返回某个参数，则返回值也映射到该参数
- 在高亮时自动应用映射关系

## 数据结构

### MultiFileAnalyzer
```rust
pub struct MultiFileAnalyzer {
    files: HashMap<String, String>,
    analyses: HashMap<String, FileAnalysis>,
    inline_mappings: Vec<InlineMapping>,
}
```

### VariableReference
```rust
pub struct VariableReference {
    pub variable: String,
    pub file_uri: String,
    pub line: usize,
    pub column: usize,
    pub is_definition: bool,
}
```

### InlineMapping
```rust
pub struct InlineMapping {
    pub call_site_file: String,
    pub call_site_line: usize,
    pub call_site_var: String,
    pub callee_file: String,
    pub callee_function: String,
    pub parameter_mappings: Vec<(String, String)>,
    pub return_mapping: Option<String>,
}
```

## 限制

1. 目前只支持文件级别的函数，不支持方法
2. 不支持循环语句中的变量追踪
3. 不支持闭包和函数指针
4. 算术表达式求值是符号性的，不进行实际计算
5. 跨文件高亮需要手动添加文件到上下文

## 未来改进

- [ ] 自动添加相关文件到上下文
- [ ] 支持impl块中的方法
- [ ] 支持循环语句分析
- [ ] 支持更复杂的表达式
- [ ] 提供重构建议（如自动内联）
- [ ] 支持跨工作区分析
