package com.example.jni;

public class NativeCalculator {
    static {
        System.loadLibrary("nativecalc");
    }

    public native int add(int a, int b);
    public native int multiply(int a, int b);
    public native String processString(String input);
    public native double computeFactorial(int n);

    public static void main(String[] args) {
        NativeCalculator calc = new NativeCalculator();

        int sum = calc.add(10, 20);
        System.out.println("add(10, 20) = " + sum);

        int product = calc.multiply(5, 6);
        System.out.println("multiply(5, 6) = " + product);

        String result = calc.processString("hello");
        System.out.println("processString(\"hello\") = " + result);

        double factorial = calc.computeFactorial(5);
        System.out.println("computeFactorial(5) = " + factorial);
    }
}
