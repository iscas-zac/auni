use aunic::{parse_function, parse_all_functions, FunctionInfo};

fn main() {
    println!("Rust Function Parser - Simple Example\n");
    println!("{}", "=".repeat(50));

    let rust_code = r#"
fn main() {
    println!("Hello, world!");
}

pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

async fn fetch(url: String) -> Result<String, Error> {
    Ok(String::from("data"))
}
"#;

    println!("Parsing Rust code:\n{}", rust_code);
    println!("{}", "=".repeat(50));

    let functions = parse_all_functions(rust_code);
    
    println!("\nFound {} functions:\n", functions.len());
    
    for func in &functions {
        print_function_info(func);
    }

    println!("\n{}", "=".repeat(50));
    println!("Parsing function at line 5:\n");
    
    if let Some(func) = parse_function(rust_code, 5) {
        print_function_info(&func);
    }
}

fn print_function_info(func: &FunctionInfo) {
    println!("Function: {}", func.name);
    println!("  Visibility: {}", func.visibility);
    
    if func.is_async {
        println!("  Async: yes");
    }
    
    if func.is_unsafe {
        println!("  Unsafe: yes");
    }
    
    if !func.parameters.is_empty() {
        println!("  Parameters:");
        for param in &func.parameters {
            println!("    {}: {}", param.name, param.ty);
        }
    }
    
    match &func.return_type {
        Some(ret) => println!("  Returns: {}", ret),
        None => println!("  Returns: ()"),
    }
    
    println!("  Lines: {}-{}", func.start_line, func.end_line);
    println!();
}
