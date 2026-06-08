# CFG 路径搜索示例

## 测试功能

函数内控制流路径分析，重点验证：

1. **CFG 执行器链**：c_clang_analyzer / java_analyzer → jni_linker → cfg_path_search / cfg_feasibility
2. **控制流图构建**：从源码解析结果构建基本块（basic_block）和指令（instruction）级别的 CFG
3. **路径搜索**：在 CFG 上查找从指定起点到终点的路径，支持最短路径、全路径、带迭代路径三种策略
4. **路径可行性分析**：判断路径在约束条件下是否可行（如分支条件互斥）

## 运行方式

```bash
cd aunic
pixi run cargo run --example cfg_path_example
```

## 预期表现

- Step 1：加载 5 个执行器（c_clang_analyzer、java_analyzer、jni_linker、cfg_path_search、cfg_feasibility）
- Step 2：DAG 构建成功，CFG 相关执行器排在 JNI 链接之后
- Step 3：所有解析与链接任务成功，产出 function / method / basic_block / instruction 节点
- Step 4：路径搜索返回 `analyzePath → Java_com_example_cfg_PathAnalyzer_classifyValue` 等路径
- Step 5：可行性分析报告路径约束满足情况

## 依赖

- `auni-clang`（C/C++ 分析工具）
- `auni-java`（Java CFG 分析工具）
