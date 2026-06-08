# AUni 示例总览

本项目的示例分为两个 crate，分别验证核心基础设施与执行器体系。

## aunic/core 示例

验证 gRPC 通信、LSP 服务、图结构操作等核心功能。

| 示例 | 文档 | 测试功能 |
|------|------|----------|
| `graph_example` | [graph_example/README.md](aunic/core/examples/graph_example/README.md) | gRPC 双向流通信与图碎片增量合并 |
| `pingpong_example` | [pingpong/README.md](aunic/core/examples/pingpong/README.md) | gRPC 编排器基础任务调度 |
| `yield_example` | [yieldtool/README.md](aunic/core/examples/yieldtool/README.md) | 任务让步（Yield）与恢复（Resume）机制 |
| `lsp_example` | [lsptool/README.md](aunic/core/examples/lsptool/README.md) | LSP Server 与 gRPC 编排器集成 |
| `lsp_without_analysis` | [lsp_without_analysis.md](aunic/core/examples/lsp_without_analysis.md) | 最简 LSP Server（无外部分析工具） |
| `lsp_analyze_example` | [lsp_analyze_example.md](aunic/core/examples/lsp_analyze_example.md) | LSP Server 集成多文件分析器 |
| `location_example` | [location_example.md](aunic/core/examples/location_example.md) | 源码位置解析与文档高亮 |
| `analyze_rebuild_simple` | [analyze_rebuild_simple.md](aunic/core/examples/analyze_rebuild_simple.md) | 多文件增量分析与引用查找 |

## aunic/executors 示例

验证基于 TOML 配置的执行器 DAG 调度与多语言分析流程。

| 示例 | 文档 | 测试功能 |
|------|------|----------|
| `axabenchmark_jni_example` | [axabenchmark_jni_example/README.md](aunic/executors/examples/axabenchmark_jni_example/README.md) | 跨语言 JNI 分析与指向分析验证 |
| `jni_example` | [jni_example/README.md](aunic/executors/examples/jni_example/README.md) | JNI 跨语言调用路径搜索 |
| `cfg_path_example` | [cfg_path_example/README.md](aunic/executors/examples/cfg_path_example/README.md) | 函数内控制流路径搜索与可行性分析 |
| `network_example` | [network_example/README.md](aunic/executors/examples/network_example/README.md) | Python 网络通信模式检测 |
| `taie_example` | [taie_example.md](aunic/executors/examples/taie_example.md) | Tai-e 静态分析框架 LSP 集成 |

## 运行方式

```bash
# core 示例
cd aunic
pixi run cargo run -p aunic --example <name>

# executors 示例
cd aunic
pixi run cargo run -p aunic-executors --example <name>
```
