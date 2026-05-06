package com.example.graph;

public class MathUtils {
    public int add(int a, int b) {
        return a + b;
    }
    
    public int subtract(int a, int b) {
        return a - b;
    }
    
    public int multiply(int a, int b) {
        return a * b;
    }
    
    public int divide(int a, int b) {
        return a / b;
    }
    
    public int abs(int n) {
        return n < 0 ? -n : n;
    }
    
    public int max(int a, int b) {
        return a > b ? a : b;
    }
    
    public int min(int a, int b) {
        return a < b ? a : b;
    }
}
