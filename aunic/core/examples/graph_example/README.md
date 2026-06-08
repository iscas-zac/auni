# 图碎片合并示例

## 测试功能

gRPC 双向流式通信与图碎片增量合并，重点验证：

1. **gRPC 工作节点连接**：Java Worker 通过 gRPC 双向流连接编排器
2. **图碎片上报与合并**：Worker 分批发送 GraphFragment，GlobalBlackboard 增量合并到中心图
3. **图查询**：通过编排器的图查询接口检索节点、边和统计信息
4. **WorkerManager 配置加载**：从 TOML 配置加载工作节点定义

## 运行方式

```bash
cd aunic
pixi run cargo run --example graph_example
```

## 预期表现

- gRPC Server 在端口 50055 启动
- Java Worker 连接并上报图碎片
- 中心图节点和边数量逐步增长
- 图查询返回正确的节点/边信息

## 依赖

- Java 运行时环境
- 示例 JAR 文件（首次运行时自动构建 `examples/graph_example/` 下的 Java 项目）
