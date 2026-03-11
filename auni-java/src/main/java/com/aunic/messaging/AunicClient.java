package com.aunic.messaging;

import com.google.gson.Gson;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.io.*;
import java.nio.charset.StandardCharsets;

public class AunicClient {
    private BufferedReader reader;
    private BufferedWriter writer;
    private Gson gson;

    public AunicClient(InputStream inputStream, OutputStream outputStream) {
        this.gson = new Gson();
        this.reader = new BufferedReader(new InputStreamReader(inputStream, StandardCharsets.UTF_8));
        this.writer = new BufferedWriter(new OutputStreamWriter(outputStream, StandardCharsets.UTF_8));
    }

    public void sendRequest(JsonObject request) throws IOException {
        String content = gson.toJson(request);
        String header = "Content-Length: " + content.length() + "\r\n\r\n";
        writer.write(header + content);
        writer.flush();
    }

    public JsonObject receiveMessage() throws IOException {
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
        
        if (contentLengthStr.isEmpty()) {
            return null;
        }
        
        int contentLength = Integer.parseInt(contentLengthStr);
        char[] buffer = new char[contentLength];
        int bytesRead = reader.read(buffer, 0, contentLength);
        
        if (bytesRead != contentLength) {
            throw new IOException("Failed to read complete message");
        }
        
        String content = new String(buffer);
        return JsonParser.parseString(content).getAsJsonObject();
    }

    public JsonObject sendAndWait(JsonObject request) throws IOException {
        sendRequest(request);
        return receiveMessage();
    }

    public void close() {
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
}
