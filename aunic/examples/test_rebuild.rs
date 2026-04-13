fn f(x: i32) -> i32 {
    x
}

fn g(y: i32) -> i32 {
    let z = y;
    let _c = 123;
    let _d = z;
    f(z)
}

fn main() {
    let a = 42;
    let b = g(a);
    println!("b = {}", b);
}
