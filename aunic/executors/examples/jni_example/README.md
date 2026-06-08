# JNI 跨语言调用路径示例

## 测试功能

JNI 跨语言调用路径分析的基础流程，重点验证：

1. **TOML 配置加载与 DAG 构建**：加载 c_clang_analyzer、java_analyzer、jni_linker 三个执行器，验证数据依赖驱动的拓扑排序
2. **增量检查**：执行器声明 `incremental = true`，重复执行时命中缓存跳过
3. **跨语言调用图构建**：C 函数与 Java 方法通过 JNI Linker 自动桥接
4. **最短调用路径搜索**：在合并后的图上查找从 Java 方法到 C native 函数的最短调用路径

## 运行方式

```bash
cd aunic
pixi run cargo run --example jni_example
```

## 预期表现

- Step 1：加载 3 个执行器，DAG 层级为 c_clang_analyzer / java_analyzer → jni_linker
- Step 2：DAG 执行成功，所有任务产出节点和边
- Step 3：图中包含 function（C）和 method（Java）节点，JNI 桥接边（jni_bridge）正确连接
- Step 4：最短路径搜索返回从 Java 方法入口到 C native 函数的调用链

## 依赖

- `auni-clang`（C/C++ 分析工具）
- `auni-java`（Java CFG 分析工具）
