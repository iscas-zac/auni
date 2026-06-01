# 调试指南

## 问题：updateCursorDecorations 没有被调用

### 检查步骤

#### 1. 重新编译扩展
```bash
cd /home/zhangchi/auni/auni_pixi/aunic/examples/location/vscode
npm run compile
```

#### 2. 重启调试
1. 停止当前的调试会话（如果正在运行）
2. 按 F5 重新启动调试
3. 在新窗口中打开一个文本文件

#### 3. 查看日志

在 VSCode 的输出面板中，选择 "Aunic LSP Simple Debug" 频道，应该看到：

**预期日志**：
```
[时间戳] Registered onDidChangeTextEditorSelection listener
[时间戳] Active text editor exists: file:///path/to/file.txt
[时间戳] updateCursorDecorations called, client: null
[时间戳] Client is null, returning
[时间戳] Starting client...
[时间戳] Client started successfully!
```

**然后，当移动光标时**：
```
[时间戳] onDidChangeTextEditorSelection triggered, textEditor: exists
[时间戳] updateCursorDecorations called, client: exists
[时间戳] Document URI: file:///path/to/file.txt, scheme: file
[时间戳] Cursor position: line 0, character 5
[时间戳] Sending cursorPositionChanged request with params: {...}
```

#### 4. 可能的问题

**问题 1：事件监听器没有触发**
- 如果看不到 `onDidChangeTextEditorSelection triggered` 日志
- 可能是 VSCode 版本问题或扩展未正确加载

**问题 2：client 为 null**
- 如果看到 `Client is null, returning`
- 说明在光标移动时，LSP 客户端还没有启动完成
- 这是正常的，只需要等待客户端启动完成

**问题 3：文档不是文件类型**
- 如果看到 `Not a file URI, clearing decorations`
- 说明打开的不是文件（例如输出面板）

#### 5. 手动测试

在新窗口中：
1. 打开一个文本文件（例如 test.txt）
2. 输入一些文本，例如 "happy day"
3. 移动光标到不同的位置
4. 观察输出面板中的日志

#### 6. 检查 LSP 服务器日志

```bash
tail -f /home/zhangchi/auni/auni_pixi/aunic/logs/location_example.log
```

应该看到：
- `Received request: aunic/cursorPositionChanged`
- `Received cursorPositionChanged: {...}`
- `Word: happy, Processed: happ`

### 常见问题

#### Q: 为什么 client 在初始时为 null？
A: 因为 `activate` 函数在 `client.start()` 完成之前就注册了事件监听器。这是正常的，只需要等待客户端启动完成。

#### Q: 为什么事件监听器没有触发？
A: 可能的原因：
1. 扩展未正确加载
2. VSCode 版本不兼容
3. 文档类型不支持

#### Q: 如何确认扩展已加载？
A: 在 VSCode 的输出面板中，应该看到扩展激活的消息：
```
[时间戳] === Aunic LSP Simple extension is activating ===
```

### 下一步

请按照上述步骤测试，并告诉我：
1. 是否看到 `Registered onDidChangeTextEditorSelection listener` 日志
2. 移动光标时是否看到 `onDidChangeTextEditorSelection triggered` 日志
3. 是否看到 `updateCursorDecorations called` 日志
4. client 的状态是什么（null 或 exists）

这些信息将帮助我定位问题。
