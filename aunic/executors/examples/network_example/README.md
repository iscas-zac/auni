# 网络通信示例

## 测试功能

Python 项目的网络通信模式检测，重点验证：

1. **纯外部工具执行器**：所有执行器均为 `external` 类型，调用 Python 分析工具
2. **命令调用检测**：识别 Python 代码中的命令行调用（subprocess.run、os.system 等）
3. **端口绑定/连接检测**：识别 socket.bind、socket.connect 等网络操作
4. **跨服务调用路径**：通过 command_call 和 port_bind / port_connect 边追踪跨服务调用链

## 运行方式

```bash
cd aunic
pixi run cargo run --example network_example
```

## 预期表现

- Step 1：加载 3 个 Python 执行器（python_analyzer、command_call_detector、port_detector）
- Step 2：DAG 构建成功，detector 依赖 analyzer 的输出
- Step 3：解析 server.py、client.py、analyze.py，产出函数/方法/类/端口/命令节点
- Step 4：检测到命令调用边（command_call）和端口边（port_bind、port_connect）
- Step 5：跨服务调用路径通过端口边连接不同服务

## 依赖

- `auni-python`（Python AST 分析工具，含 auni_python_worker.py、command_call_detector.py、port_detector.py）
