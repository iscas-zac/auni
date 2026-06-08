# Tai-e 集成示例

## 测试功能

通过 LSP Server 集成 Tai-e 静态分析框架，重点验证：

1. **LSP Server 与外部分析框架集成**：将 Tai-e 作为 LSP 内联工具注册
2. **JAR 文件分析**：通过 `analyzeJar` action 触发 Tai-e 对 Java JAR 的调用图分析
3. **Tree-sitter 集成**：注册内置 Tree-sitter 解析器，提供基础代码理解
4. **LSP 日志桥接**：将 aunic 内部日志通过 LSP 窗口通知呈现给用户

## 运行方式

```bash
cd aunic
pixi run cargo run --example taie_example
```

启动后作为 LSP Server 等待 VS Code 连接，通过 VS Code 命令面板触发 `analyzeJar` action。

## 预期表现

- LSP Server 成功启动并等待客户端连接
- VS Code 连接后，执行 `analyzeJar` 命令触发 Tai-e 分析
- 分析完成后，调用图节点和边通过 LSP 通知返回
- 日志信息通过 LSP 窗口消息展示

## 依赖

- Tai-e 框架（需设置 `TAIE_HOME` 环境变量）
- 待分析的 JAR 文件（默认查找 `analyzed_projects/Jlama/jlama-core/target/jlama-core-0.9.0-beta.jar`）
