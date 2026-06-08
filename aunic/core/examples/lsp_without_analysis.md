# LSP 无分析模式示例

## 测试功能

最简 LSP Server 配置，不依赖外部分析工具，重点验证：

1. **LSP Server 基础功能**：hover 请求响应、action 注册与执行
2. **on_hover 回调**：对任意位置返回固定提示文本
3. **on_action 回调**：注册 `ping` 和 `listWorkers` 两个 action
4. **无 gRPC 依赖**：纯 LSP 模式，不需要 Worker 或编排器

## 运行方式

```bash
cd aunic
pixi run cargo run --example lsp_without_analysis
```

## 预期表现

- LSP Server 成功启动
- 鼠标悬停返回 "42"
- `ping` action 返回 `{"pong": true, "timestamp": "..."}`
- `listWorkers` action 返回 `{"workers": []}`

## 依赖

- VS Code 扩展（auni LSP Client）
