# LSP Server 示例

## 测试功能

LSP Server 与 gRPC 编排器的集成，重点验证：

1. **LSP Server 启动**：作为 Language Server 等待 VS Code 客户端连接
2. **gRPC Worker 管理**：LSP Server 与 gRPC 编排器共享 WorkerManager
3. **多线程架构**：LSP 线程、编排器线程、gRPC 线程并行运行
4. **日志持久化**：日志写入文件供调试

## 运行方式

```bash
cd aunic
pixi run cargo run --example lsp_example
```

启动后作为 LSP Server 等待 VS Code 连接。

## 预期表现

- LSP Server 成功启动
- gRPC Server 在端口 50055 启动
- VS Code 连接后可触发分析操作
- 日志写入 `logs/lsp_example.log`

## 依赖

- VS Code 扩展（auni LSP Client）
