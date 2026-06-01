# Auni Location Example

这个示例展示了如何在 VSCode 中实现跨文件的词汇标记功能，并在 LSP 服务器端处理词汇。

## 功能

### 1. 词汇标记（自动）

当光标移动到某个词上时，会自动标记所有打开文件中的相同词（去除结尾的 'y'）。

**示例**：
- 文件 a.txt 内容：`happy day`
- 文件 b.txt 内容：`happy world`
- 当光标在 a.txt 的 "happy" 上时，会标记 a.txt 和 b.txt 中的所有 "happ"（去除了结尾的 'y'）

### 2. 跳转到定义（手动）

在某个词上按 **F12** 或右键选择 **"转到定义"**，会显示所有打开文件中相同词的位置列表，点击可跳转。

**示例**：
- 文件 a.txt 内容：`hello world`
- 文件 b.txt 内容：`hello there`
- 在 a.txt 的 "hello" 上按 F12，会显示：
  1. a.txt:1:0 - "hello"
  2. b.txt:1:0 - "hello"
- 点击任意一项可跳转到对应位置

### 3. Hover 提示

将鼠标悬停在某个词上，会显示该词的内容。

## 使用方法

### 1. 编译 Rust LSP 服务器

```bash
cd /home/zhangchi/auni/auni_pixi/aunic
pixi run cargo build --example location_example
```

### 2. 安装 VSCode 扩展依赖

```bash
cd /home/zhangchi/auni/auni_pixi/aunic/examples/location/vscode
npm install
npm run compile
```

### 3. 调试扩展

1. 在 VSCode 中打开 `auni_pixi` 工作区
2. 按 F5 启动调试
3. 在新窗口中打开多个文本文件（例如 a.txt 和 b.txt）
4. 在 a.txt 中输入一些文本，例如 "happy day"
5. 在 b.txt 中也输入一些文本，例如 "happy time"
6. 将光标移动到任意一个 "happy" 上
7. 会看到所有打开文件中的 "happ" 都被红色下划线标记（因为去掉了结尾的 'y'）

### 4. 测试 Hover 功能

1. 在打开的文本文件中，将鼠标悬停在任意词上
2. 应该会看到一个悬停提示，显示 "Word: [词汇内容]"
3. 在 VSCode 的输出面板中查看 "Aunic LSP Simple Debug" 频道，应该能看到 hover 请求的日志

**注意**：
- 确保打开的文件是支持的文件类型（plaintext, markdown, rust, python, java, javascript, typescript）
- 如果 hover 不工作，请检查 VSCode 的输出面板中的日志

## 技术实现

### LSP 服务器功能

1. **Hover 提示**：`textDocument/hover`
   - 返回光标所在位置的词

2. **Definition 跳转**：`textDocument/definition`
   - 搜索所有打开文档中的相同词
   - 返回所有匹配位置的列表
   - VSCode 自动显示快速选择列表

3. **自定义请求**：`aunic/cursorPositionChanged`
   - 当光标位置改变时发送
   - 返回处理后的词（去除结尾的 'y'）

### VSCode 扩展功能

1. **光标位置监听**：`onDidChangeTextEditorSelection`
   - 监听光标位置变化
   - 发送请求到 LSP 服务器

2. **文本装饰**：`TextEditorDecorationType`
   - 使用红色下划线标记词汇
   - 跨文件同步更新

## 实现细节

### LSP 服务器 (Rust)

#### Hover 功能
```rust
.on_hover(move |uri, position, docs| {
    if let Some(content) = docs.get(uri) {
        if let Some(word) = find_word_at_position(&content, position) {
            return Some(format!("Word: {}", word));
        }
    }
    Some("42".to_string())
})
```

#### Definition 功能
```rust
.on_definition(move |uri, position, docs| {
    let mut all_locations = Vec::new();
    
    if let Some(content) = docs.get(uri) {
        if let Some(word) = find_word_at_position(&content, position) {
            // Search in all open documents
            for entry in docs.iter() {
                let locations = find_all_occurrences(entry.value(), &word, entry.key());
                all_locations.extend(locations);
            }
        }
    }
    
    all_locations
})
```

#### 词汇处理
```rust
fn process_word(word: &str) -> String {
    if word.ends_with('y') {
        word[..word.len()-1].to_string()
    } else {
        word.to_string()
    }
}
```

### VSCode 扩展 (TypeScript)

#### 光标位置监听
```typescript
context.subscriptions.push(
    vscode.window.onDidChangeTextEditorSelection((event) => {
        if (event.textEditor) {
            updateCursorDecorations(event.textEditor);
        }
    })
);
```

#### 发送请求
```typescript
client.sendRequest('aunic/cursorPositionChanged', params)
    .then((result: any) => {
        if (result && result.word) {
            highlightWordInAllEditors(result.word);
        }
    });
```

## 示例场景

假设你有两个文件：

**a.txt:**
```
happy day
this is happy
```

**b.txt:**
```
happy there
another happy
```

当你将光标移动到任意一个 "happy" 上时：
1. LSP 服务器接收到光标位置
2. 查找到词 "happy"
3. 去掉结尾的 'y'，得到 "happ"
4. 返回 "happ" 给 VSCode
5. VSCode 在所有打开文件中高亮 "happ"

注意：如果文件中有 "happ" 这个词，它也会被高亮。

## 注意事项

### LSP 服务器日志配置

**重要**：LSP 服务器必须将日志输出到文件，而不是标准输出。因为 LSP 协议使用标准输入/输出进行通信，如果日志打印到标准输出，会干扰 LSP 协议的通信。

在 `location_example.rs` 中，我们使用：
```rust
let log_path = std::path::PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic/logs/location_example.log");
init_logger(false, Some(log_path));
```

**错误的做法**：
```rust
init_logger(true, None);  // 这会导致 LSP 通信失败
```

### LSP 响应格式

LSP 协议要求响应必须包含 `result` 或 `error` 字段。如果 handler 返回 `None`，我们会返回 `null` 作为 result：

```rust
let resp = Response {
    id: req.id.clone(),
    result: result.or(Some(serde_json::Value::Null)),
    error: None,
};
```

### URI 过滤

VSCode 扩展只处理文件 URI，避免处理输出面板等非文件 URI：

```typescript
if (document.uri.scheme !== 'file') {
    clearAllDecorations();
    return;
}
```

### 日志文件位置

LSP 服务器的日志文件位于：
```
/home/zhangchi/auni/auni_pixi/aunic/logs/location_example.log
```

你可以通过查看日志文件来调试 LSP 服务器的行为。

## 支持的语言

- plaintext
- markdown
- rust
- python
- java
- javascript
- typescript
