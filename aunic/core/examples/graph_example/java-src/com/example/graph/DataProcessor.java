package com.example.graph;

public class DataProcessor {
    private Calculator calculator;
    private Logger logger;
    
    public DataProcessor() {
        this.calculator = new Calculator();
        this.logger = new Logger();
    }
    
    public int processSum(int[] numbers) {
        logger.log("Processing sum of " + numbers.length + " numbers");
        int sum = 0;
        for (int num : numbers) {
            sum = calculator.add(sum, num);
        }
        return sum;
    }
    
    public int processProduct(int[] numbers) {
        logger.log("Processing product of " + numbers.length + " numbers");
        int product = 1;
        for (int num : numbers) {
            product = calculator.multiply(product, num);
        }
        return product;
    }
    
    public double processAverage(int[] numbers) {
        int sum = processSum(numbers);
        return calculator.divide(sum, numbers.length);
    }
    
    public int processFactorial(int n) {
        logger.log("Computing factorial of " + n);
        return calculator.factorial(n);
    }
}
