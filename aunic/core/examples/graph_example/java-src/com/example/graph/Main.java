package com.example.graph;

public class Main {
    public static void main(String[] args) {
        DataProcessor processor = new DataProcessor();
        
        int[] numbers = {1, 2, 3, 4, 5};
        
        int sum = processor.processSum(numbers);
        System.out.println("Sum: " + sum);
        
        int product = processor.processProduct(numbers);
        System.out.println("Product: " + product);
        
        double average = processor.processAverage(numbers);
        System.out.println("Average: " + average);
        
        int factorial = processor.processFactorial(5);
        System.out.println("Factorial of 5: " + factorial);
    }
}
