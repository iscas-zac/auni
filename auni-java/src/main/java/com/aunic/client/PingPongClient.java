package com.aunic.client;

import java.util.Scanner;

public class PingPongClient {
    public static void main(String[] args) {
        System.out.println("PingPongClient starting...");
        System.out.println("Arguments: " + java.util.Arrays.toString(args));
        System.out.println("Current directory: " + System.getProperty("user.dir"));
        
        Scanner scanner = new Scanner(System.in);
        System.out.println("PingPongClient started, waiting for input...");
        
        try {
            while (true) {
                System.out.println("Waiting for next line...");
                if (scanner.hasNextLine()) {
                    String input = scanner.nextLine();
                    System.out.println("Received: " + input);
                    
                    if (input.equals("ping")) {
                        System.out.println("[AUNIC] pong");
                    } else if (input.equals("exit")) {
                        System.out.println("Exiting...");
                        break;
                    } else {
                        System.out.println("Unknown command: " + input);
                    }
                } else {
                    System.out.println("No more input, exiting...");
                    break;
                }
            }
        } catch (Exception e) {
            System.err.println("Error: " + e.getMessage());
            e.printStackTrace();
        } finally {
            System.out.println("Closing scanner...");
            scanner.close();
            System.out.println("PingPongClient exited");
        }
    }
}
