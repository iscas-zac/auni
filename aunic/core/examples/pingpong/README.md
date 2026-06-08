# Ping-Pong 示例

## 测试功能

gRPC 编排器的基础任务调度，重点验证：

1. **gRPC Server/Worker 通信**：Worker 通过双向流连接编排器
2. **任务提交与完成**：编排器下发 StartTask 命令，Worker 返回 TaskCompleted
3. **事件驱动架构**：编排器通过 OrchestrationEvent 驱动状态机
4. **OutboundEvent 广播**：任务状态变更通过广播通道通知订阅者

## 运行方式

```bash
cd aunic
pixi run cargo run --example pingpong_example
```

## 预期表现

- gRPC Server 在端口 50051 启动
- Worker 连接并声明就绪
- 提交 ping 任务后收到 pong 响应
- 任务完成事件正确广播

## 依赖

- Java 运行时环境（pingpong Worker 为 Java 实现）
