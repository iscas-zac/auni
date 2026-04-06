use aunic::{RustFunctionParser, parse_function, parse_all_functions, parse_function_by_name};

fn main() {
    println!("=== Rust Function Parser Example ===\n");

    let source = r#"
pub fn calculate_sum(a: i32, b: i32) -> i32 {
    a + b
}

async fn fetch_data(url: String) -> Result<String, Error> {
    let response = reqwest::get(&url).await?;
    let text = response.text().await?;
    Ok(text)
}

fn private_helper() {
    println!("This is a private function");
}

pub unsafe fn dangerous_operation(ptr: *mut i32) {
    *ptr = 42;
}
"#;

    println!("Source code:\n{}\n", source);
    println!("{}", "=".repeat(60));
    println!("Parsing all functions...\n");

    let functions = parse_all_functions(source);
    
    for (idx, func) in functions.iter().enumerate() {
        println!("Function #{}:", idx + 1);
        println!("  Name: {}", func.name);
        println!("  Visibility: {}", func.visibility);
        println!("  Is async: {}", func.is_async);
        println!("  Is unsafe: {}", func.is_unsafe);
        
        if !func.parameters.is_empty() {
            println!("  Parameters:");
            for param in &func.parameters {
                println!("    - {}: {}", param.name, param.ty);
            }
        }
        
        if let Some(ref ret_type) = func.return_type {
            println!("  Return type: {}", ret_type);
        } else {
            println!("  Return type: ()");
        }
        
        println!("  Lines: {} - {}", func.start_line, func.end_line);
        println!();
    }

    println!("{}", "=".repeat(60));
    println!("Parsing function by name 'fetch_data'...\n");
    
    if let Some(func) = parse_function_by_name(source, "fetch_data") {
        println!("Found function:");
        println!("  Name: {}", func.name);
        println!("  Visibility: {}", func.visibility);
        println!("  Is async: {}", func.is_async);
        println!("  Parameters:");
        for param in &func.parameters {
            println!("    - {}: {}", param.name, param.ty);
        }
        println!();
    }

    println!("{}", "=".repeat(60));
    println!("Parsing function at line 6...\n");
    
    if let Some(func) = parse_function(source, 6) {
        println!("Found function at line 6:");
        println!("  Name: {}", func.name);
        println!("  Visibility: {}", func.visibility);
        println!("  Is async: {}", func.is_async);
        println!();
    }

    println!("{}", "=".repeat(60));
    println!("Creating parser instance for detailed analysis...\n");
    
    let parser = RustFunctionParser::new(source.to_string());
    
    if let Some(func) = parser.parse_function_by_name("calculate_sum") {
        println!("Function: {}", func.name);
        println!("Body:\n{}", func.body);
        println!();
        
        let json = serde_json::to_string_pretty(&func).unwrap();
        println!("JSON representation:\n{}", json);
    }
}
