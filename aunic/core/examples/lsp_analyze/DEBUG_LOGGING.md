# 日志功能测试指南

## 修复的问题

### 问题1: Logger结构设计问题
之前的`sender`字段设计为`Option<Mutex<NotificationSender>>`，这导致在sender未设置时无法正常工作。

**修复**: 改为`Mutex<Option<NotificationSender>>`，这样：
- Mutex总是存在，可以随时lock
- sender可以在运行时设置和更新

### 问题2: Logger初始化时机
之前在`on_start`回调中初始化logger，但此时可能已经有日志输出。

**修复**: 在`main()`函数开始时就初始化logger，确保所有日志都能被捕获。

## 当前实现

```rust
struct LspLogger {
    sender: Mutex<Option<aunic::NotificationSender>>,
}

impl LspLogger {
    fn new() -> Self {
        Self { sender: Mutex::new(None) }
    }
    
    fn set_sender(&self, sender: aunic::NotificationSender) {
        *self.sender.lock().unwrap() = Some(sender);
    }
}

impl log::Log for LspLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.target().starts_with("aunic::")
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let message = format!("[{}] {}", record.target(), record.args());
            
            if let Ok(sender_mutex) = self.sender.lock() {
                if let Some(sender) = sender_mutex.as_ref() {
                    let typ = match record.level() {
                        Level::Error => lsp_types::MessageType::ERROR,
                        Level::Warn => lsp_types::MessageType::WARNING,
                        Level::Info => lsp_types::MessageType::INFO,
                        Level::Debug | Level::Trace => lsp_types::MessageType::LOG,
                    };
                    let _ = sender.log_message(&message, typ);
                }
            }
        }
    }
}
```

## 工作流程

1. **启动时**:
   - `main()`函数调用`init_lsp_logger()`
   - Logger被初始化，但sender为None
   - 所有日志被记录但不会发送到客户端

2. **LSP连接建立后**:
   - `on_start`回调被调用
   - 设置sender到logger
   - 之后的所有日志都会发送到客户端

3. **日志输出**:
   - 所有`aunic::`开头的日志会被捕获
   - 通过`window/logMessage`通知发送到客户端
   - VSCode的traceChannel显示日志

## 测试步骤

### 1. 编译
```bash
cd /home/zhangchi/auni/auni_pixi/aunic
cargo build --example lsp_analyze_example
cd examples/lsp_analyze/vscode
npm run compile
```

### 2. 启动扩展
1. 在VSCode中打开`examples/lsp_analyze/vscode`目录
2. 按F5启动扩展开发宿主
3. 在新窗口中打开`test_logging.rs`

### 3. 查看日志
1. 打开"输出"面板 (View -> Output)
2. 选择"Aunic LSP Analyze Trace"频道
3. 应该看到类似这样的日志：

```
[2025-04-07T18:00:15.123Z] [aunic::lsp_analyze] LSP server started and logger initialized
[2025-04-07T18:00:20.456Z] [aunic::lsp_analyze] Hover request for: file:///path/to/test_logging.rs at line 10
[2025-04-07T18:00:25.789Z] [aunic::lsp_analyze] Document highlight request for: file:///path/to/test_logging.rs at line 15
[2025-04-07T18:00:30.012Z] [aunic::lsp_analyze] Found 3 highlights for variable a
```

### 4. 测试功能
- **Hover测试**: 将鼠标悬停在变量`a`上，应该看到变量信息
- **高亮测试**: 点击变量`a`，应该高亮所有`a`的使用处
- **日志查看**: 在traceChannel中查看详细的处理日志

## 调试技巧

### 如果没有日志输出

1. **检查LSP服务器是否启动**:
   - 查看VSCode的"输出"面板
   - 应该看到"Server started"消息

2. **检查日志级别**:
   ```rust
   log::set_max_level(log::LevelFilter::Debug);
   ```
   确保设置了正确的日志级别

3. **检查日志目标**:
   ```rust
   metadata.target().starts_with("aunic::")
   ```
   确保日志的target以`aunic::`开头

4. **手动测试**:
   在Rust代码中添加：
   ```rust
   log::info!(target: "aunic::test", "Test message");
   ```

### 如果sender未设置

检查`on_start`回调是否被调用：
```rust
.on_start(|sender| {
    log::info!(target: "aunic::lsp_analyze", "on_start called");
    set_logger_sender(sender);
})
```

## 预期行为

1. **启动阶段**: Logger初始化，但日志不会发送到客户端
2. **连接建立**: sender被设置，之后的日志会发送
3. **正常运行**: 所有日志实时显示在traceChannel中
4. **错误处理**: 如果发送失败，日志会被丢弃（不会panic）

## 日志格式

```
[时间戳] [日志目标] 日志内容
```

示例：
```
[2025-04-07T18:00:15.123Z] [aunic::lsp_analyze] Hover request for: file:///path/to/file.rs at line 10
```
