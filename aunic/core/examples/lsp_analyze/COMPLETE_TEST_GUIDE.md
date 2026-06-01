# LSP日志功能完整测试指南

## 修复内容

### 1. Rust端修复
- ✅ 修复了Logger结构设计（`Mutex<Option<NotificationSender>>`）
- ✅ 在`main()`函数开始时初始化logger
- ✅ 添加了`eprintln!`调试输出到stderr
- ✅ 在`on_start`回调中设置sender

### 2. VSCode扩展修复
- ✅ 重写了整个extension.ts文件
- ✅ 创建了两个输出频道：
  - **Debug频道**: 显示扩展自身的调试信息
  - **Trace频道**: 显示Rust端的日志信息
- ✅ 添加了详细的日志记录
- ✅ 正确注册了`window/logMessage`通知监听器

## 测试步骤

### 第一步：编译

```bash
# 编译Rust LSP服务器
cd /home/zhangchi/auni/auni_pixi/aunic
cargo build --example lsp_analyze_example

# 编译VSCode扩展
cd examples/lsp_analyze/vscode
npm run compile
```

### 第二步：启动扩展

1. 在VSCode中打开 `/home/zhangchi/auni/auni_pixi/aunic/examples/lsp_analyze/vscode` 目录
2. 按 `F5` 启动扩展开发宿主
3. 一个新的VSCode窗口会打开

### 第三步：查看日志

在新窗口中：

1. **打开输出面板**：
   - 菜单：`View` → `Output`
   - 或快捷键：`Ctrl+Shift+U` (Linux/Windows) / `Cmd+Shift+U` (Mac)

2. **查看Debug频道**：
   - 在输出面板右上角的下拉菜单中选择 **"Aunic LSP Analyze Debug"**
   - 应该看到：
     ```
     [2025-04-07T18:00:15.123Z] Activating Aunic LSP Analyze extension...
     [2025-04-07T18:00:15.125Z] Found LSP server at: /home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_analyze_example
     [2025-04-07T18:00:15.126Z] Registering notification handler...
     [2025-04-07T18:00:15.127Z] Starting LSP client...
     [2025-04-07T18:00:15.130Z] LSP client started successfully
     [2025-04-07T18:00:15.131Z] Aunic LSP Analyze extension activated successfully
     ```

3. **查看Trace频道**：
   - 切换到 **"Aunic LSP Analyze Trace"** 频道
   - 应该看到：
     ```
     [2025-04-07T18:00:15.130Z] [aunic::lsp_analyze] LSP server started and logger initialized
     ```

### 第四步：测试功能

1. **打开测试文件**：
   - 在新窗口中打开 `/home/zhangchi/auni/auni_pixi/aunic/examples/lsp_analyze/test_logging.rs`

2. **查看Debug频道**：
   - 应该看到：
     ```
     [2025-04-07T18:00:20.456Z] Document opened: /home/zhangchi/auni/auni_pixi/aunic/examples/lsp_analyze/test_logging.rs
     ```

3. **测试Hover功能**：
   - 将鼠标悬停在变量 `a` 上
   - 在Trace频道中应该看到：
     ```
     [2025-04-07T18:00:25.789Z] [aunic::lsp_analyze] Hover request for: file:///home/zhangchi/auni/auni_pixi/aunic/examples/lsp_analyze/test_logging.rs at line 10
     ```

4. **测试高亮功能**：
   - 点击变量 `a`
   - 在Trace频道中应该看到：
     ```
     [2025-04-07T18:00:30.012Z] [aunic::lsp_analyze] Document highlight request for: file:///home/zhangchi/auni/auni_pixi/aunic/examples/lsp_analyze/test_logging.rs at line 10
     [2025-04-07T18:00:30.015Z] [aunic::lsp_analyze] Found 3 highlights for variable a
     ```

## 查看Rust端的stderr输出

如果你想看到Rust端的`eprintln!`输出：

### 方法1：在终端中运行

```bash
cd /home/zhangchi/auni/auni_pixi/aunic
RUST_LOG=debug RUST_BACKTRACE=1 ./target/debug/examples/lsp_analyze_example
```

然后在另一个终端发送LSP请求：

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":"file:///tmp","capabilities":{}}}' | ./target/debug/examples/lsp_analyze_example
```

### 方法2：查看VSCode的开发者工具

1. 在扩展开发宿主窗口中按 `Ctrl+Shift+I` (Linux/Windows) / `Cmd+Option+I` (Mac)
2. 打开"Console"标签
3. 查看stderr输出

## 预期输出总结

### Debug频道（扩展日志）
```
[时间戳] Activating Aunic LSP Analyze extension...
[时间戳] Found LSP server at: /path/to/lsp_analyze_example
[时间戳] Registering notification handler...
[时间戳] Starting LSP client...
[时间戳] LSP client started successfully
[时间戳] Aunic LSP Analyze extension activated successfully
[时间戳] Document opened: /path/to/file.rs
[时间戳] Received log message: [aunic::lsp_analyze] LSP server started and logger initialized
```

### Trace频道（Rust日志）
```
[时间戳] [aunic::lsp_analyze] LSP server started and logger initialized
[时间戳] [aunic::lsp_analyze] Hover request for: file:///path/to/file.rs at line 10
[时间戳] [aunic::lsp_analyze] Document highlight request for: file:///path/to/file.rs at line 15
[时间戳] [aunic::lsp_analyze] Found 3 highlights for variable a
```

## 故障排除

### 如果Debug频道没有输出

1. **检查扩展是否激活**：
   - 按 `Ctrl+Shift+P` (Linux/Windows) / `Cmd+Shift+P` (Mac)
   - 输入 "Developer: Show Running Extensions"
   - 查看是否列出了 "Aunic LSP Analyze"

2. **检查服务器路径**：
   - 确认 `/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_analyze_example` 存在
   - 确认文件有执行权限

### 如果Trace频道没有输出

1. **检查LSP服务器是否启动**：
   - 在Debug频道中查看是否有 "LSP client started successfully"

2. **检查on_start回调**：
   - 在开发者工具的Console中查看是否有 `[DEBUG] on_start callback called`

3. **手动测试日志**：
   - 在Rust代码中添加：
     ```rust
     eprintln!("[MANUAL] Test message");
     log::info!(target: "aunic::test", "Test log message");
     ```

### 如果仍然没有输出

1. **重启VSCode扩展开发宿主**
2. **清理并重新编译**：
   ```bash
   cd /home/zhangchi/auni/auni_pixi/aunic
   cargo clean
   cargo build --example lsp_analyze_example
   cd examples/lsp_analyze/vscode
   npm run compile
   ```

## 调试技巧

### 添加更多日志

在Rust代码中：
```rust
log::debug!(target: "aunic::lsp_analyze", "Debug message: {}", some_value);
log::info!(target: "aunic::lsp_analyze", "Info message: {}", some_value);
log::warn!(target: "aunic::lsp_analyze", "Warning message: {}", some_value);
log::error!(target: "aunic::lsp_analyze", "Error message: {}", some_value);
```

在TypeScript代码中：
```typescript
log(`Debug message: ${someValue}`);
console.log(`Console message: ${someValue}`);
```

### 检查LSP通信

在VSCode扩展中启用LSP通信日志：
```typescript
const clientOptions: LanguageClientOptions = {
    // ... 其他选项
    traceOutputChannel: traceChannel,
};
```

## 成功标志

当你看到以下内容时，说明一切正常：

1. ✅ Debug频道显示扩展激活和启动信息
2. ✅ Trace频道显示Rust端的日志
3. ✅ Hover功能正常工作
4. ✅ 高亮功能正常工作
5. ✅ 所有日志都有时间戳和正确的格式
