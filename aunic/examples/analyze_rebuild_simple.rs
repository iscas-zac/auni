use aunic::MultiFileAnalyzer;
use std::fs;
use std::path::Path;

fn main() {
    env_logger::Builder::new()
        .filter_level(log::LevelFilter::Info)
        .init();
    
    let path = Path::new("examples/test_rebuild.rs");
    let content = fs::read_to_string(path).expect("Failed to read file");
    let uri = format!("file://{}", path.canonicalize().unwrap().to_string_lossy());
    
    let mut analyzer = MultiFileAnalyzer::new();
    analyzer.add_file(uri.clone(), content);
    
    println!("\n=== Analysis Complete ===");
    println!("Check the logs above for detailed intermediate results.");
    
    // Test get_references to see the final union results
    println!("\n=== Reference Test ===");
    let refs = analyzer.get_references(&uri, 13, 8); // let a = 42;
    println!("References for 'a' at line 13:");
    for (i, ref_) in refs.iter().enumerate() {
        println!("  {}. {} (def: {}) at {}:{}", 
            i+1, 
            ref_.variable_id.variable_name, 
            ref_.is_definition, 
            ref_.variable_id.line, 
            ref_.variable_id.column);
    }
}
