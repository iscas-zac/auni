# Yield/Resume 示例

## 测试功能

任务让步（Yield）与恢复（Resume）机制，重点验证：

1. **TaskYield 事件**：Worker 在执行过程中主动让步，暂停当前任务
2. **ResumeTask 命令**：编排器向 Worker 下发恢复指令，指定恢复目标函数
3. **多 Worker 协作**：Worker A 让步后，编排器调度 Worker B 处理中间结果，再恢复 Worker A
4. **GlobalBlackboard 状态传递**：通过黑板存储中间结果，跨 Worker 共享

## 运行方式

```bash
cd aunic
pixi run cargo run --example yield_example
```

## 预期表现

- gRPC Server 在端口 50053 启动
- tool_a 执行任务后让步（Yield）
- 编排器检测到让步，调度 tool_b 处理中间结果
- 编排器恢复 tool_a，tool_a 继续执行并完成

## 依赖

- Java 运行时环境（yield Worker 为 Java 实现）
