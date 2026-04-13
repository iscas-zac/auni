# 测试日志功能

## 修复的问题

之前的错误是因为`log::set_logger`被调用了两次：
1. `init_lsp_logger()` 中调用了一次
2. `aunic::init_logger()` 中又调用了一次

## 解决方案

现在只在`on_start`回调中初始化一次logger：
1. 在`on_start`回调中调用`init_lsp_logger()`
2. 设置logger的sender
3. 所有日志都会通过LSP协议发送到客户端

## 测试步骤

1. 编译LSP服务器：
```bash
cargo build --example lsp_analyze_example
```

2. 编译VSCode扩展：
```bash
cd examples/lsp_analyze/vscode
npm run compile
```

3. 在VSCode中按F5启动扩展开发宿主

4. 打开一个Rust文件

5. 查看"Aunic LSP Analyze Trace"输出面板

## 预期日志输出

在traceChannel中应该看到：
```
[2025-04-07T17:52:15.123Z] [aunic::lsp_analyze] LSP server started and logger initialized
[2025-04-07T17:52:20.456Z] [aunic::lsp_analyze] Hover request for: file:///path/to/file.rs at line 10
[2025-04-07T17:52:25.789Z] [aunic::lsp_analyze] Document highlight request for: file:///path/to/file.rs at line 15
```

## 日志级别

- ERROR: 红色显示
- WARN: 黄色显示
- INFO: 普通显示
- DEBUG/TRACE: 灰色显示

所有`aunic::`开头的日志都会被发送到客户端。
