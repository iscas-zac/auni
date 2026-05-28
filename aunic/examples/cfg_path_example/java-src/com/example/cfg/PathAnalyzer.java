package com.example.cfg;

public class PathAnalyzer {
    static {
        System.loadLibrary("pathanalyzer");
    }

    public native int classifyValue(int value);
    public native int sumWithGuard(int[] arr);
    public native String dispatchCommand(String cmd, int arg);
    public native double iterativeSqrt(double value, int iterations);
    public native int nestedLoopSearch(int[] data, int target);

    public int analyzePath(int[] data, String strategy) {
        int result = 0;

        if (strategy.equals("classify")) {
            for (int v : data) {
                result += classifyValue(v);
            }
        } else if (strategy.equals("sum")) {
            result = sumWithGuard(data);
        } else if (strategy.equals("search")) {
            int target = data.length > 0 ? data[0] : 0;
            result = nestedLoopSearch(data, target);
        } else {
            result = -1;
        }

        return result;
    }

    public String processWithFallback(String cmd, int arg) {
        String result = dispatchCommand(cmd, arg);
        if (result == null || result.startsWith("unknown")) {
            double approx = iterativeSqrt((double) arg, 100);
            return String.format("fallback(sqrt): %.4f", approx);
        }
        return result;
    }

    public static void main(String[] args) {
        PathAnalyzer analyzer = new PathAnalyzer();

        int[] testData = {5, -3, 10, 0, 42};

        int classified = analyzer.analyzePath(testData, "classify");
        System.out.println("classify result: " + classified);

        int summed = analyzer.analyzePath(testData, "sum");
        System.out.println("sum result: " + summed);

        String dispatched = analyzer.processWithFallback("factorial", 6);
        System.out.println("dispatch result: " + dispatched);

        String fallback = analyzer.processWithFallback("invalid", 16);
        System.out.println("fallback result: " + fallback);
    }
}
