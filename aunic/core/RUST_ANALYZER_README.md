# Rust Function Parser

这个模块提供了Rust函数解析功能，可以解析Rust源代码中的函数定义并提取详细信息。

## 功能特性

- 解析单个函数（通过行号或函数名）
- 解析所有函数
- 提取函数元数据：
  - 函数名
  - 可见性（public/private）
  - 是否为async函数
  - 是否为unsafe函数
  - 参数列表（名称和类型）
  - 返回类型
  - 函数体
  - 起始和结束行号

## 使用的Crate

- **`syn`** - Rust源代码解析库，用于解析AST
- **`proc-macro2`** - 提供token流处理和span位置信息
- **`quote`** - 用于类型转换为字符串

## API使用

### 1. 解析所有函数

```rust
use aunic::parse_all_functions;

let source = r#"
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}
"#;

let functions = parse_all_functions(source);
for func in functions {
    println!("Function: {}", func.name);
    println!("Visibility: {}", func.visibility);
}
```

### 2. 通过函数名解析

```rust
use aunic::parse_function_by_name;

let source = r#"
fn main() {
    println!("Hello");
}
"#;

if let Some(func) = parse_function_by_name(source, "main") {
    println!("Found function: {}", func.name);
}
```

### 3. 通过行号解析

```rust
use aunic::parse_function;

let source = r#"
fn foo() {
    // line 2
}
"#;

if let Some(func) = parse_function(source, 2) {
    println!("Function at line 2: {}", func.name);
}
```

### 4. 使用RustFunctionParser

```rust
use aunic::RustFunctionParser;

let source = r#"
pub async fn fetch(url: String) -> Result<String, Error> {
    Ok(String::from("data"))
}
"#;

let parser = RustFunctionParser::new(source.to_string());
let functions = parser.parse_all_functions();

for func in functions {
    println!("Name: {}", func.name);
    println!("Is async: {}", func.is_async);
    println!("Parameters: {:?}", func.parameters);
}
```

## 示例

### 运行简单示例

```bash
cargo run --example example
```

### 运行详细分析示例

```bash
cargo run --example analysis_example
```

### 运行LSP服务器

```bash
cargo run --example lsp_analysis_example
```

## LSP服务器功能

`lsp_analysis_example.rs` 提供了一个LSP服务器，支持以下功能：

### 1. Hover功能

当鼠标悬停在Rust文件的函数上时，会显示函数的详细信息：
- 函数名和可见性
- 是否为async/unsafe
- 参数列表
- 返回类型

### 2. 自定义命令

- **`parseFunction`** - 解析文件中的所有函数
  ```json
  {
    "uri": "file:///path/to/file.rs"
  }
  ```

- **`getFunctionByName`** - 通过名称获取函数信息
  ```json
  {
    "uri": "file:///path/to/file.rs",
    "name": "function_name"
  }
  ```

- **`getFunctionAtLine`** - 获取指定行的函数信息
  ```json
  {
    "uri": "file:///path/to/file.rs",
    "line": 10
  }
  ```

- **`ping`** - 测试服务器连接

## 数据结构

### FunctionInfo

```rust
pub struct FunctionInfo {
    pub name: String,
    pub visibility: String,
    pub is_async: bool,
    pub is_unsafe: bool,
    pub parameters: Vec<FunctionParameter>,
    pub return_type: Option<String>,
    pub body: String,
    pub start_line: usize,
    pub end_line: usize,
}
```

### FunctionParameter

```rust
pub struct FunctionParameter {
    pub name: String,
    pub ty: String,
}
```

## 实现细节

### 行号计算

由于`syn`库的`DelimSpan`类型不直接提供`start()`和`end()`方法，我们使用了一个简单的方法来计算函数的结束行号：

1. 从函数开始行开始扫描
2. 计算大括号的嵌套层级
3. 当大括号层级归零时，即为函数结束行

这种方法简单可靠，能够正确处理嵌套的代码块。

### 类型转换

使用`quote`库将`syn::Type`转换为字符串表示：

```rust
fn type_to_string(&self, ty: &Type) -> String {
    quote::quote!(#ty).to_string().replace(' ', "")
}
```

## 限制

- 目前只支持解析文件级别的函数，不支持trait方法或impl块中的方法
- 不支持解析宏生成的函数
- 函数体提取依赖于行号，对于多行函数可能包含额外的空白

## 未来改进

- 支持解析impl块中的方法
- 支持解析trait方法
- 提供更精确的span位置信息
- 支持解析函数属性和文档注释
