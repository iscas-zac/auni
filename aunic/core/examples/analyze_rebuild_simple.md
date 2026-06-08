# 多文件分析重建示例

## 测试功能

MultiFileAnalyzer 的增量分析与引用查找，重点验证：

1. **多文件分析**：添加文件后构建跨文件变量引用关系
2. **引用查找**：`get_references()` 返回变量的所有出现位置（定义与使用）
3. **增量重建**：文件修改后增量更新分析结果

## 运行方式

```bash
cd aunic
pixi run cargo run --example analyze_rebuild_simple
```

## 预期表现

- 成功分析 `examples/test_rebuild.rs`
- `get_references()` 返回变量 `a` 的定义和所有使用位置
- 每个引用包含变量名、是否为定义、行号和列号

## 依赖

无外部依赖。
