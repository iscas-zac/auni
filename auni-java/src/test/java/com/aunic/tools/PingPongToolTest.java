package com.aunic.tools;

import com.google.gson.Gson;
import com.google.gson.JsonObject;
import org.junit.jupiter.api.Test;

import java.io.*;
import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

public class PingPongToolTest {
    @Test
    public void testPingPong() throws Exception {
        // 创建管道用于进程间通信
        PipedInputStream toolInput = new PipedInputStream();
        PipedOutputStream testOutput = new PipedOutputStream(toolInput);
        
        PipedInputStream testInput = new PipedInputStream();
        PipedOutputStream toolOutput = new PipedOutputStream(testInput);
        
        // 启动PingPongTool
        PingPongTool tool = new PingPongTool(toolInput, toolOutput);
        Thread toolThread = new Thread(tool::start);
        toolThread.start();
        
        // 等待工具启动
        Thread.sleep(1000);
        
        // 发送ping请求
        Gson gson = new Gson();
        JsonObject pingRequest = new JsonObject();
        pingRequest.addProperty("jsonrpc", "2.0");
        pingRequest.addProperty("id", 1);
        pingRequest.addProperty("method", "ping");
        
        JsonObject params = new JsonObject();
        params.addProperty("message", "Hello");
        pingRequest.add("params", params);
        
        String pingContent = gson.toJson(pingRequest);
        String pingHeader = "Content-Length: " + pingContent.length() + "\r\n\r\n";
        testOutput.write((pingHeader + pingContent).getBytes(StandardCharsets.UTF_8));
        testOutput.flush();
        
        // 接收pong响应
        BufferedReader reader = new BufferedReader(new InputStreamReader(testInput, StandardCharsets.UTF_8));
        String contentLengthStr = "";
        String line;
        
        while ((line = reader.readLine()) != null) {
            if (line.isEmpty()) {
                break;
            }
            if (line.startsWith("Content-Length:")) {
                contentLengthStr = line.substring("Content-Length:".length()).trim();
            }
        }
        
        int contentLength = Integer.parseInt(contentLengthStr);
        char[] buffer = new char[contentLength];
        reader.read(buffer, 0, contentLength);
        
        String responseContent = new String(buffer);
        JsonObject response = gson.fromJson(responseContent, JsonObject.class);
        
        // 验证响应
        assertEquals(1, response.get("id").getAsInt());
        assertTrue(response.has("result"));
        assertEquals("pong", response.getAsJsonObject("result").get("result").getAsString());
        
        // 发送stop请求
        JsonObject stopRequest = new JsonObject();
        stopRequest.addProperty("jsonrpc", "2.0");
        stopRequest.addProperty("id", 2);
        stopRequest.addProperty("method", "stop");
        
        String stopContent = gson.toJson(stopRequest);
        String stopHeader = "Content-Length: " + stopContent.length() + "\r\n\r\n";
        testOutput.write((stopHeader + stopContent).getBytes(StandardCharsets.UTF_8));
        testOutput.flush();
        
        // 接收stop响应
        contentLengthStr = "";
        while ((line = reader.readLine()) != null) {
            if (line.isEmpty()) {
                break;
            }
            if (line.startsWith("Content-Length:")) {
                contentLengthStr = line.substring("Content-Length:".length()).trim();
            }
        }
        
        contentLength = Integer.parseInt(contentLengthStr);
        buffer = new char[contentLength];
        reader.read(buffer, 0, contentLength);
        
        responseContent = new String(buffer);
        response = gson.fromJson(responseContent, JsonObject.class);
        
        // 验证响应
        assertEquals(2, response.get("id").getAsInt());
        assertTrue(response.has("result"));
        assertEquals("stopped", response.getAsJsonObject("result").get("result").getAsString());
        
        // 等待工具线程结束
        toolThread.join(5000);
        
        // 清理资源
        testOutput.close();
        toolOutput.close();
        reader.close();
    }
}