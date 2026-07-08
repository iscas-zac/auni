package com.example.jni;

public class NativeCalculator {
    static {
        System.loadLibrary("nativecalc");
    }

    public native static int add(int a, int b);

    public static void main(String[] args) {
        Object obj = new Object();







        int sum = add(10, 20);
        System.out.println(sum);
    }
}
