package com.example.graph;

public class Calculator {
    private MathUtils mathUtils;
    
    public Calculator() {
        this.mathUtils = new MathUtils();
    }
    
    public int add(int a, int b) {
        return mathUtils.add(a, b);
    }
    
    public int subtract(int a, int b) {
        return mathUtils.subtract(a, b);
    }
    
    public int multiply(int a, int b) {
        return mathUtils.multiply(a, b);
    }
    
    public int divide(int a, int b) {
        if (b == 0) {
            throw new IllegalArgumentException("Cannot divide by zero");
        }
        return mathUtils.divide(a, b);
    }
    
    public int power(int base, int exponent) {
        int result = 1;
        for (int i = 0; i < exponent; i++) {
            result = mathUtils.multiply(result, base);
        }
        return result;
    }
    
    public int factorial(int n) {
        if (n <= 1) {
            return 1;
        }
        return mathUtils.multiply(n, factorial(n - 1));
    }
}
