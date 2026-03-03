package com.aunic.messaging;

public class PingPongExample {
    public static void main(String[] args) {
        System.out.println("启动Java客户端，连接到aunic服务器...");
        
        try {
            LspClient client = new LspClient(new String[]{"./aunic/target/debug/aunic"});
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
            client.sendRequest(shutdownRequest);
            
            Thread.sleep(500);
            
            JsonObject exitNotification = new JsonObject();
            exitNotification.addProperty("jsonrpc", "2.0");
            exitNotification.addProperty("method", "exit");
            client.sendRequest(exitNotification);
            
            System.out.println("测试完成，关闭客户端...");
            client.close();
            
        } catch (Exception e) {
            System.err.println("发生错误: " + e.getMessage());
            e.printStackTrace();
        }
    }
}
