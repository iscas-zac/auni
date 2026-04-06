# 测试指南

## 重新编译和测试

### 1. 重新编译 Rust LSP 服务器

```bash
cd /home/zhangchi/auni/auni_pixi/aunic
pixi run cargo build --example location_example
```

### 2. 重新编译 VSCode 扩展

```bash
cd /home/zhangchi/auni/auni_pixi/aunic/examples/location/vscode
npm run compile
```

### 3. 启动调试

1. 在 VSCode 中打开 `auni_pixi` 工作区
2. 按 F5 启动调试
3. 在新窗口中打开一个文本文件（例如 test.txt）

### 4. 测试 Hover 功能

1. 在文本文件中输入一些内容，例如：
   ```
   hello world
   happy day
   this is a test
   ```

2. 将鼠标悬停在任意词上（例如 "hello"）
3. 应该会看到一个悬停提示，显示 "Word: hello"

### 5. 查看日志

在 VSCode 的输出面板中：
1. 选择 "Aunic LSP Simple Debug" 频道
2. 应该能看到类似以下的日志：
   ```
   >>> HOVER REQUEST at file:///path/to/test.txt:0:0
       document text length: 35
   <<< HOVER RESULT: {"contents":{"kind":"plaintext","value":"Word: hello"},"range":null}
   ```

### 6. 测试词汇标记功能

1. 打开多个文本文件（例如 a.txt 和 b.txt）
2. 在 a.txt 中输入：`happy day`
3. 在 b.txt 中输入：`happy time`
4. 将光标移动到任意一个 "happy" 上
5. 应该看到所有文件中的 "happ" 都被红色下划线标记

## 常见问题

### 1. Hover 不工作

**检查文件类型**：
- 确保打开的文件是支持的类型（plaintext, markdown, rust, python, java, javascript, typescript）
- 如果是 .txt 文件，VSCode 可能会将其识别为 plaintext

**检查日志**：
- 在 VSCode 的输出面板中查看 "Aunic LSP Simple Debug" 频道
- 如果看不到 hover 请求日志，可能是 VSCode 没有发送请求

**检查 LSP 服务器日志**：
- LSP 服务器会打印日志到标准错误输出
- 可以在终端中查看服务器的日志输出

### 2. 词汇标记不工作

**检查 LSP 连接**：
- 确保 LSP 服务器已经启动并连接成功
- 在 VSCode 的输出面板中查看是否有连接成功的消息

**检查光标位置**：
- 确保光标在一个有效的词上
- 词必须由字母、数字或下划线组成

### 3. 日志不显示

**检查输出频道**：
- 在 VSCode 的输出面板中，确保选择了正确的频道
- 应该选择 "Aunic LSP Simple Debug" 或 "Aunic LSP Simple Trace"

**检查日志级别**：
- VSCode 扩展配置了 `RUST_LOG: 'debug'`，应该能看到详细的日志

## 调试技巧

### 1. 查看 LSP 通信

在 VSCode 扩展的 middleware 中，所有的请求和响应都会被记录：
- `>>> SEND REQUEST` 表示发送请求
- `<<< RESPONSE` 表示收到响应
- `>>> HOVER REQUEST` 表示 hover 请求

### 2. 查看 LSP 服务器日志

LSP 服务器会打印详细的日志，包括：
- 接收到的请求
- 查找到的词
- 处理后的词

### 3. 手动测试 LSP 服务器

可以直接运行 LSP 服务器，手动发送 LSP 请求进行测试：

```bash
cd /home/zhangchi/auni/auni_pixi/aunic
pixi run cargo run --example location_example
```

然后手动输入 LSP 请求（需要按照 LSP 协议格式）。

## 预期行为

### Hover 功能

1. **鼠标悬停**：当鼠标悬停在词上时，显示悬停提示
2. **提示内容**：显示 "Word: [词汇内容]"
3. **日志记录**：在输出面板中记录 hover 请求和响应

### 词汇标记功能

1. **光标移动**：当光标移动到词上时，发送请求给 LSP 服务器
2. **词汇处理**：LSP 服务器查找词并去掉结尾的 'y'
3. **跨文件标记**：在所有打开的文件中标记处理后的词
4. **实时更新**：光标移动时自动更新标记
