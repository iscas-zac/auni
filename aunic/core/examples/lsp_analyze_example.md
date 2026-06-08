# LSP 分析模式示例

## 测试功能

LSP Server 集成多文件分析器，重点验证：

1. **LSP + MultiFileAnalyzer 集成**：在 LSP Server 中注册多文件 Rust 分析器
2. **文档高亮**：基于变量分析实现 Document Highlight 功能
3. **LSP 日志桥接**：将分析器日志通过 LSP 窗口通知呈现
4. **Tree-sitter 辅助**：结合 Tree-sitter 解析提供代码理解

## 运行方式

```bash
cd aunic
pixi run cargo run --example lsp_analyze_example
```

## 预期表现

- LSP Server 成功启动
- 打开 Rust 文件后，变量高亮功能可用
- 分析日志通过 LSP 窗口消息展示

## 依赖

- VS Code 扩展（auni LSP Client）
