package com.example.jni;

public class DataProcessor {
    private NativeCalculator calculator;

    public DataProcessor() {
        this.calculator = new NativeCalculator();
    }

    public int processData(int[] values) {
        int sum = 0;
        for (int v : values) {
            sum = calculator.add(sum, v);
        }
        return sum;
    }

    public int scaleData(int value, int factor) {
        return calculator.multiply(value, factor);
    }

    public String formatResult(String label, int value) {
        return calculator.processString(label + ": " + value);
    }
}
