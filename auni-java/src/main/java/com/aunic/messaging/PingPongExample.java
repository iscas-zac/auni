package com.aunic.messaging;

import com.google.gson.JsonObject;

import java.io.*;

public class PingPongExample {
    public static void main(String[] args) {
        System.out.println("启动Java客户端，连接到aunic服务器...");
        
        Process serverProcess = null;
        AunicClient client = null;
        
        try {
            // 创建服务器进程
            ProcessBuilder pb = new ProcessBuilder("../aunic/target/debug/aunic");
            pb.redirectErrorStream(false);
            serverProcess = pb.start();
            
            // 创建Aunic客户端，传递输入输出流
            client = new AunicClient(serverProcess.getInputStream(), serverProcess.getOutputStream());
            PingPongHandler handler = new PingPongHandler(client);
            
            System.out.println("客户端已连接，开始pingpong测试...");
            
            for (int i = 1; i <= 5; i++) {
                System.out.println("\n=== 第 " + i + " 次pingpong ===");
                
                JsonObject response = handler.sendPing(i);
                handler.handlePong(response);
                
                Thread.sleep(1000);
            }
            
            System.out.println("\n=== 发送关闭请求 ===");
            JsonObject shutdownRequest = new JsonObject();
            shutdownRequest.addProperty("jsonrpc", "2.0");
            shutdownRequest.addProperty("id", 999);
            shutdownRequest.addProperty("method", "shutdown");
            
            // 发送shutdown请求并等待响应
            JsonObject shutdownResponse = client.sendAndWait(shutdownRequest);
            System.out.println("收到shutdown响应: " + shutdownResponse);
            
            // 发送exit通知
            JsonObject exitNotification = new JsonObject();
            exitNotification.addProperty("jsonrpc", "2.0");
            exitNotification.addProperty("method", "exit");
            client.sendRequest(exitNotification);
            System.out.println("发送exit通知");
            
            System.out.println("测试完成，等待服务器进程结束...");
            
            // 等待服务器进程结束，最多等待3秒
            if (serverProcess != null) {
                try {
                    if (serverProcess.waitFor(3, java.util.concurrent.TimeUnit.SECONDS)) {
                        System.out.println("服务器进程已退出，退出码: " + serverProcess.exitValue());
                    } else {
                        System.out.println("服务器进程未在3秒内退出，正在强制终止...");
                        serverProcess.destroy();
                        if (serverProcess.waitFor(2, java.util.concurrent.TimeUnit.SECONDS)) {
                            System.out.println("服务器进程已被强制终止，退出码: " + serverProcess.exitValue());
                        } else {
                            System.out.println("服务器进程强制终止失败");
                            serverProcess.destroyForcibly();
                        }
                    }
                } catch (InterruptedException e) {
                    System.err.println("等待服务器进程退出时被中断: " + e.getMessage());
                    serverProcess.destroy();
                }
            }
            
            System.out.println("关闭客户端...");
            client.close();
            
        } catch (Exception e) {
            System.err.println("发生错误: " + e.getMessage());
            e.printStackTrace();
        } finally {
            // 确保客户端和服务器进程被关闭
            if (client != null) {
                client.close();
            }
            if (serverProcess != null && serverProcess.isAlive()) {
                serverProcess.destroy();
            }
        }
    }
}
