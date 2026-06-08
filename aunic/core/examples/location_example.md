# 源码位置示例

## 测试功能

源码位置（FilePosition / TextRange）解析与操作，重点验证：

1. **光标位置定位**：根据 LSP Position 在源码文本中定位单词
2. **位置转换**：行号/列号与偏移量的相互转换
3. **文档高亮**：基于光标位置生成 Document Highlight

## 运行方式

```bash
cd aunic
pixi run cargo run --example location_example
```

## 预期表现

- 成功解析源码文本中的光标位置
- 正确提取光标下的标识符
- 生成对应的 Document Highlight

## 依赖

无外部依赖。
