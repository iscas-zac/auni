package com.aunic.messaging;

import com.google.gson.Gson;
import com.google.gson.JsonObject;

public class PingPongHandler {
    private AunicClient client;
    private Gson gson;

    public PingPongHandler(AunicClient client) {
        this.client = client;
        this.gson = new Gson();
    }

    public JsonObject createPingMessage(int id) {
        JsonObject message = new JsonObject();
        message.addProperty("jsonrpc", "2.0");
        message.addProperty("id", id);
        message.addProperty("method", "ping");
        
        JsonObject params = new JsonObject();
        params.addProperty("message", "Hello from Java!");
        message.add("params", params);
        
        return message;
    }

    public JsonObject sendPing(int id) throws Exception {
        JsonObject pingMessage = createPingMessage(id);
        System.out.println("发送Ping: " + pingMessage);
        return client.sendAndWait(pingMessage);
    }

    public void handlePong(JsonObject response) {
        if (response.has("result")) {
            String result = response.getAsJsonObject("result").get("result").getAsString();
            System.out.println("收到Pong: " + result);
        } else if (response.has("error")) {
            System.err.println("收到错误: " + response.get("error"));
        }
    }
}
