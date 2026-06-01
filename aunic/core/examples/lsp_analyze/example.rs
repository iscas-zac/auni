fn helper_add(a: i32, b: i32) -> i32 {
    a + b
}

fn helper_multiply(x: i32, y: i32) -> i32 {
    x * y
}

fn process_data(value: i32) -> i32 {
    let x = value;
    let y = x;
    let result = helper_add(x, y);
    result
}

fn calculate_total(base: i32, multiplier: i32) -> i32 {
    let temp = base;
    let doubled = helper_multiply(temp, 2);
    let added = helper_add(doubled, multiplier);
    added
}

fn complex_calculation(input: i32) -> i32 {
    let a = input;
    let b = a;
    let c = b;
    
    if a > 10 {
        let d = helper_add(a, b);
        let e = d;
        e
    } else {
        let f = helper_multiply(a, c);
        let g = f;
        g
    }
}

fn main() {
    let num1 = 5;
    let num2 = 10;
    
    let result1 = process_data(num1);
    let result2 = calculate_total(num2, 3);
    let result3 = complex_calculation(15);
    
    println!("Results: {}, {}, {}", result1, result2, result3);
}
