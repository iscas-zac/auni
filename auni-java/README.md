# Aunic Java Client

这是一个用于与aunic LSP服务器通信的Java客户端库，支持pingpong消息传输。

## 项目结构

```
java-lib/
├── pom.xml                                    # Maven配置文件
├── src/
│   └── main/
│       └── java/
│           └── com/
│               └── aunic/
│                   └── messaging/
│                       ├── LspClient.java        # LSP客户端核心类
│                       └── PingPongHandler.java  # PingPong消息处理类
└── examples/
    └── PingPongExample.java              # 示例程序
```

## 功能特性

- **LSP协议支持**: 实现了标准的LSP协议通信
- **PingPong消息**: 支持简单的pingpong消息传输
- **进程通信**: 通过标准输入输出与aunic服务器进行通信
- **JSON处理**: 使用Gson库进行JSON序列化和反序列化

## 构建项目

使用Maven构建项目：

```bash
mvn -f java-lib/pom.xml package
```

或者使用pixi：

```bash
pixi run build-java
```

## 运行示例程序

运行示例程序与aunic服务器进行pingpong通信：

```bash
mvn -f java-lib/pom.xml exec:java -Dexec.mainClass=com.aunic.messaging.PingPongExample
```

或者使用pixi：

```bash
pixi run run-java-example
```

## 使用示例

```java
import com.aunic.messaging.LspClient;
import com.aunic.messaging.PingPongHandler;
import com.google.gson.JsonObject;

public class Example {
    public static void main(String[] args) {
        try {
            // 创建LSP客户端，连接到aunic服务器
            LspClient client = new LspClient(new String[]{"./aunic/target/debug/aunic"});
            PingPongHandler handler = new PingPongHandler(client);
            
            // 发送ping请求
            JsonObject response = handler.sendPing(1);
            handler.handlePong(response);
            
            // 关闭客户端
            client.close();
        } catch (Exception e) {
            e.printStackTrace();
        }
    }
}
```

## 依赖项

- Java 17+
- Maven 3.6+
- Gson 2.10.1

## LSP协议

客户端使用标准的LSP协议进行通信：

1. **请求格式**:
   ```
   Content-Length: <length>
   
   {"jsonrpc":"2.0","id":<id>,"method":"<method>","params":{...}}
   ```

2. **响应格式**:
   ```
   Content-Length: <length>
   
   {"jsonrpc":"2.0","id":<id>,"result":{...}}
   ```

## 支持的消息类型

- **ping**: 发送ping请求，服务器返回pong响应
- **shutdown**: 关闭服务器
- **exit**: 退出通知

## 开发

### 添加新的消息类型

1. 在`PingPongHandler.java`中添加新的消息创建方法
2. 在`LspClient.java`中处理新的消息类型
3. 在aunic服务器中添加相应的处理逻辑

### 测试

运行测试：

```bash
mvn -f java-lib/pom.xml test
```

或者使用pixi：

```bash
pixi run test-java
```

## 许可证

MIT License
