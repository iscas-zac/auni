// Test file for LSP logging functionality

fn helper_add(a: i32, b: i32) -> i32 {
    a + b
}

fn helper_multiply(x: i32, y: i32) -> i32 {
    x * y
}

fn process_data(value: i32) -> i32 {
    let a = value;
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
    let result = process_data(15);
    println!("Result: {}", result);
}
