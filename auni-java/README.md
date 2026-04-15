# Aunic Java Worker

这是一个用于构建 gRPC Worker 的 Java 库，可以与 aunic 编排器进行通信。

## 项目结构

```
auni-java/
├── build.gradle.kts                          # Gradle 配置文件
├── settings.gradle.kts                       # Gradle 设置
├── src/
│   └── main/
│       └── java/
│           └── com/
│               └── aunic/
│                   ├── worker/
│                   │   ├── AunicWorker.java    # Worker 基类
│                   │   ├── TaskHandler.java    # 任务处理器接口
│                   │   ├── TaskContext.java    # 任务上下文
│                   │   └── WorkerLogger.java   # 日志工具
│                   └── examples/
│                       └── PingPongWorker.java # 示例 Worker
```

## 功能特性

- **gRPC 通信**: 使用 gRPC 双向流与编排器通信
- **TaskHandler 接口**: 简单易用的任务处理器接口
- **链式处理器**: 支持多个处理器按顺序处理任务
- **自动日志**: 内置日志轮转和文件记录

## 构建项目

使用 Gradle 构建项目：

```bash
pixi run build-auni-java
```

构建 fatJar（包含所有依赖）：

```bash
pixi run fat-auni-java
```

## 快速开始

### 1. 创建自定义 Worker

```java
import com.aunic.worker.AunicWorker;
import com.aunic.worker.TaskHandler;
import com.aunic.worker.TaskContext;

public class MyWorker {
    public static void main(String[] args) throws Exception {
        AunicWorker.WorkerConfig config = AunicWorker.WorkerConfig.fromArgs(args, "my-worker");

        AunicWorker worker = new AunicWorker(config.workerId, config.port, config.logDir)
            .addHandler(new MyTaskHandler());
        
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            worker.shutdown();
        }));

        worker.start();
    }
    
    static class MyTaskHandler implements TaskHandler {
        @Override
        public boolean canHandle(String functionSignature) {
            return functionSignature.startsWith("myapp.");
        }
        
        @Override
        public String handle(String traceId, String functionSignature, String projectPath, TaskContext context) {
            context.logInfo("Handling: " + functionSignature);
            // 实现你的任务处理逻辑
            return "result";
        }
    }
}
```

### 2. 运行 Worker

```bash
pixi run java -cp auni-java/build/libs/aunic-java-all-0.1.0.jar com.example.MyWorker \
    --port=50051 \
    --worker-id=my-worker-1 \
    --log-dir=./logs
```

## TaskHandler 接口

```java
public interface TaskHandler {
    String handle(String traceId, String functionSignature, String projectPath, TaskContext context);
    
    default boolean canHandle(String functionSignature) {
        return true;
    }
}
```

- `canHandle`: 判断是否可以处理该函数签名
- `handle`: 执行任务并返回结果

## TaskContext

```java
public class TaskContext {
    public String getWorkerId();
    public String getTraceId();
    public WorkerLogger getLogger();
    public void logInfo(String message);
    public void logError(String message);
    public void logError(String message, Throwable t);
}
```

## 命令行参数

| 参数 | 说明 | 默认值 |
|------|------|--------|
| `--port=` | gRPC 服务端口 | 50051 |
| `--host=` | gRPC 服务地址 | 127.0.0.1 |
| `--worker-id=` | Worker ID | pingpong-java |
| `--log-dir=` | 日志目录 | ./logs |

## 依赖项

- Java 11+
- Gradle 9.x
- gRPC 1.58.0
- Protobuf 3.24.0

## 示例: PingPongWorker

```bash
pixi run java -cp auni-java/build/libs/aunic-java-all-0.1.0.jar com.aunic.examples.PingPongWorker
```

支持的函数签名：
- `ping` - 返回 `pong from Java worker`
- `echo:<message>` - 返回 `echo: <message>`

## 许可证

MIT License
