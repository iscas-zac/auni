package com.aunic.tools;

import com.google.gson.Gson;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.io.*;
import java.nio.charset.StandardCharsets;

public class PingPongTool {
    private BufferedReader reader;
    private BufferedWriter writer;
    private Gson gson;
    private boolean running;

    public PingPongTool(InputStream inputStream, OutputStream outputStream) {
        this.gson = new Gson();
        this.reader = new BufferedReader(new InputStreamReader(inputStream, StandardCharsets.UTF_8));
        this.writer = new BufferedWriter(new OutputStreamWriter(outputStream, StandardCharsets.UTF_8));
        this.running = true;
    }

    public void start() {
        System.out.println("PingPongTool started");
        while (running) {
            try {
                JsonObject request = receiveMessage();
                if (request != null) {
                    handleRequest(request);
                }
            } catch (Exception e) {
                if (running) {
                    e.printStackTrace();
                }
            }
        }
        System.out.println("PingPongTool stopped");
    }

    private JsonObject receiveMessage() throws IOException {
        String line = reader.readLine();
        if (line == null) {
            return null;
        }
        
        // 检查是否是Content-Length头部
        if (line.startsWith("Content-Length:")) {
            String contentLengthStr = line.substring("Content-Length:".length()).trim();
            // 读取空行
            reader.readLine();
            
            int contentLength = Integer.parseInt(contentLengthStr);
            char[] buffer = new char[contentLength];
            int bytesRead = reader.read(buffer, 0, contentLength);
            
            if (bytesRead != contentLength) {
                throw new IOException("Failed to read complete message");
            }
            
            String content = new String(buffer);
            return JsonParser.parseString(content).getAsJsonObject();
        } else {
            // 直接处理简单的JSON字符串
            return JsonParser.parseString(line).getAsJsonObject();
        }
    }

    private void handleRequest(JsonObject request) throws IOException {
        if (request.has("method")) {
            String method = request.get("method").getAsString();
            int id = request.get("id").getAsInt();
            
            switch (method) {
                case "ping":
                    handlePing(request, id);
                    break;
                case "stop":
                    handleStop(id);
                    break;
                default:
                    sendError(id, "Method not supported");
                    break;
            }
        }
    }

    private void handlePing(JsonObject request, int id) throws IOException {
        JsonObject response = new JsonObject();
        response.addProperty("jsonrpc", "2.0");
        response.addProperty("id", id);
        
        JsonObject result = new JsonObject();
        result.addProperty("result", "pong");
        response.add("result", result);
        
        sendResponse(response);
        System.out.println("Received ping, sent pong");
    }

    private void handleStop(int id) throws IOException {
        JsonObject response = new JsonObject();
        response.addProperty("jsonrpc", "2.0");
        response.addProperty("id", id);
        
        JsonObject result = new JsonObject();
        result.addProperty("result", "stopped");
        response.add("result", result);
        
        sendResponse(response);
        System.out.println("Received stop command, stopping...");
        running = false;
    }

    private void sendError(int id, String message) throws IOException {
        JsonObject response = new JsonObject();
        response.addProperty("jsonrpc", "2.0");
        response.addProperty("id", id);
        
        JsonObject error = new JsonObject();
        error.addProperty("code", -32601);
        error.addProperty("message", message);
        response.add("error", error);
        
        sendResponse(response);
    }

    private void sendResponse(JsonObject response) throws IOException {
        String content = gson.toJson(response);
        String header = "Content-Length: " + content.length() + "\r\n\r\n";
        writer.write(header + content);
        writer.flush();
    }

    public void stop() {
        running = false;
        close();
    }

    private void close() {
        try {
            if (writer != null) {
                writer.close();
            }
            if (reader != null) {
                reader.close();
            }
        } catch (IOException e) {
            e.printStackTrace();
        }
    }

    public static void main(String[] args) {
        PingPongTool tool = new PingPongTool(System.in, System.out);
        tool.start();
    }
}