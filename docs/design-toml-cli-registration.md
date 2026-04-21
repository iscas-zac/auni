# TOML 与命令行参数注册设计文档

## 背景

当前 Aunic 的工具和交互注册通过 Rust 代码硬编码完成：

```rust
LspServer::new()
    .register_tool(ToolDescriptor::new("taie", "0.5.4", ToolType::Inline))
    .register_builtin_treesitter()
    .on_action("analyzeJar", |params, ctx| { ... })
    .run();
```

这种方式要求每次添加工具或交互时修改源码并重新编译。为了支持更灵活的配置方式，需要设计 TOML 配置文件注册和命令行参数注册两种替代方案。

## 目标

1. **TOML 注册**：通过 `.toml` 配置文件声明工具和交互，运行时自动加载
2. **命令行参数注册**：通过命令行参数指定工具名称和配置
3. **向后兼容**：现有代码注册方式继续有效，三种方式可以共存
4. **去重**：同一工具不应被重复注册

## 设计

### 1. TOML 配置格式

```toml
[[tool]]
name = "taie"
version = "0.5.4"
type = "Inline"       # Inline | Builtin | External
description = "Tai-e Java analysis framework"

[[tool.interaction]]
name = "analyzeJar"
description = "Analyze a JAR file"

[[tool.interaction]]
name = "analyzeJavaSources"
description = "Analyze Java source files"

[[tool]]
name = "treesitter"
version = "0.1.0"
type = "Builtin"
description = "Tree-sitter parser integration"
# Builtin 工具不需要声明 interactions，由框架自动提供
```

对于 External 工具（外部进程），需要额外声明启动方式：

```toml
[[tool]]
name = "external_analyzer"
version = "1.0.0"
type = "External"
description = "External analysis tool"

[tool.launch]
command = "/usr/bin/analyzer"
args = ["--mode=lsp"]
working_dir = "/tmp"
env = { RUST_LOG = "debug" }

[[tool.interaction]]
name = "runAnalysis"
description = "Run full analysis"
```

### 2. Rust API

在 `LspServer` 上添加方法：

```rust
impl LspServer {
    /// 从 TOML 文件加载工具注册
    pub fn register_tools_from_toml(self, path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let config = load_tool_config_from_toml(&path.as_ref().to_path_buf())?;
        for tool in config.tools {
            self = self.register_tool(tool);
        }
        Ok(self)
    }

    /// 从命令行参数注册工具
    /// 格式：--tool name:version:type [--interaction name:description]...
    pub fn register_tool_from_args(self) -> Self {
        // 解析 std::env::args()
        // --tool taie:0.5.4:Inline
        // --interaction analyzeJar:"Analyze a JAR file"
        // ...
    }
}
```

### 3. TOML 数据结构

```rust
#[derive(Debug, serde::Deserialize)]
struct ToolConfigFile {
    tool: Vec<ToolTomlConfig>,
}

#[derive(Debug, serde::Deserialize)]
struct ToolTomlConfig {
    name: String,
    version: String,
    #[serde(rename = "type")]
    tool_type: String,  // "Inline" | "Builtin" | "External"
    description: Option<String>,
    interaction: Option<Vec<InteractionTomlConfig>>,
    launch: Option<LaunchConfig>,
}

#[derive(Debug, serde::Deserialize)]
struct InteractionTomlConfig {
    name: String,
    description: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
struct LaunchConfig {
    command: String,
    args: Option<Vec<String>>,
    working_dir: Option<PathBuf>,
    env: Option<HashMap<String, String>>,
}
```

### 4. 命令行参数格式

```
aunic --tool taie:0.5.4:Inline \
      --interaction analyzeJar:"Analyze JAR" \
      --interaction analyzeJavaSources:"Analyze sources" \
      --tool treesitter:0.1.0:Builtin
```

解析规则：
- `--tool <name>:<version>:<type>` — 注册一个工具
- `--interaction <name>:<description>` — 为最近声明的 `--tool` 添加交互
- `--config <path>` — 指定 TOML 配置文件路径

### 5. 注册优先级与去重

当多种注册方式同时使用时：

1. 代码中的 `register_tool()` 优先级最高
2. TOML 配置次之
3. 命令行参数优先级最低

去重规则：如果同一 `name` 的工具已被注册，后续注册将被忽略并输出 warning 日志。

### 6. 与 `on_action` 的关系

TOML 和命令行参数注册只声明工具和交互的**元信息**（名称、描述等），不绑定具体实现。实际的交互逻辑仍需通过代码中的 `on_action()` 注册。

如果 TOML 中声明了某个 interaction 但代码中没有对应的 `on_action()`，该 interaction 会在 Workers 视图中显示，但调用时会返回错误。

对于 External 工具，interaction 的实现由外部进程提供，不需要 `on_action()`。

### 7. 实现步骤

1. 定义 TOML 数据结构和反序列化
2. 实现 `load_tool_config_from_toml()` 函数
3. 在 `LspServer` 上实现 `register_tools_from_toml()`
4. 实现命令行参数解析
5. 在 `LspServer` 上实现 `register_tool_from_args()`
6. 添加去重逻辑
7. 更新 VSCode 共享库以支持 External 工具的启动/停止
8. 编写示例和测试

### 8. 与现有 `AnalysisTaskConfig` 的关系

`analysis_task.rs` 中已有 `load_task_config_from_toml()` 和 `AnalysisTaskConfig`，用于配置分析任务。本设计中的工具注册 TOML 是不同层面的配置：

- **工具注册 TOML**：声明有哪些工具可用、它们的交互接口是什么
- **分析任务 TOML**（已有）：声明分析任务的执行流程、依赖关系

两者可以合并到同一个 TOML 文件中，也可以分开。合并时的结构：

```toml
[[tool]]
name = "taie"
version = "0.5.4"
type = "Inline"

[[tool.interaction]]
name = "analyzeJar"
description = "Analyze a JAR file"

[[task]]
name = "full_analysis"
type = "external"
command = "taie"
args = ["--analyze"]
depends_on = []
```

具体是否合并，留待实现时决定。
