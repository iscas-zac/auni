fn foo() {
    let x = 1;
    let y = x;
    println!("foo: x = {}, y = {}", x, y);
}

fn bar() {
    let x = 2;
    let z = x;
    println!("bar: x = {}, z = {}", x, z);
}

fn main() {
    foo();
    bar();
}
