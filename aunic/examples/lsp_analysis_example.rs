use aunic::{init_logger, LspServer, parse_function, parse_all_functions, parse_function_by_name};

fn main() {
    let log_path = std::path::PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic/logs/lsp_analysis_example.log");
    init_logger(false, Some(log_path));

    log::info!(target: "aunic::lsp_analysis", "Starting LSP server with Rust function analysis...");

    LspServer::new()
        .on_hover(|uri, position, documents| {
            log::info!(target: "aunic::lsp_analysis", "Hover request for: {} at line {}", uri, position.line + 1);

            if let Some(text) = documents.get(uri) {
                if uri.ends_with(".rs") {
                    let line_number = (position.line + 1) as usize;
                    
                    if let Some(func_info) = parse_function(&text, line_number) {
                        let mut hover_text = format!("**Function: {}**\n", func_info.name);
                        hover_text.push_str(&format!("Visibility: {}\n", func_info.visibility));
                        
                        if func_info.is_async {
                            hover_text.push_str("Async: yes\n");
                        }
                        if func_info.is_unsafe {
                            hover_text.push_str("Unsafe: yes\n");
                        }
                        
                        if !func_info.parameters.is_empty() {
                            hover_text.push_str("\nParameters:\n");
                            for param in &func_info.parameters {
                                hover_text.push_str(&format!("  {}: {}\n", param.name, param.ty));
                            }
                        }
                        
                        if let Some(ref ret_type) = func_info.return_type {
                            hover_text.push_str(&format!("\nReturns: {}", ret_type));
                        }
                        
                        log::info!(target: "aunic::lsp_analysis", "Found function: {}", func_info.name);
                        return Some(hover_text);
                    }
                }
            }
            
            log::info!(target: "aunic::lsp_analysis", "No function found at position");
            None
        })
        .on_action("parseFunction", |params, ctx| {
            log::info!(target: "aunic::lsp_analysis", "parseFunction action called");
            
            if let Some(uri) = params.get("uri").and_then(|u| u.as_str()) {
                if let Some(text) = ctx.documents.get(uri) {
                    let functions = parse_all_functions(&text);
                    
                    log::info!(target: "aunic::lsp_analysis", "Found {} functions in {}", functions.len(), uri);
                    
                    return Some(serde_json::json!({
                        "uri": uri,
                        "functions": functions,
                        "count": functions.len()
                    }));
                }
            }
            
            None
        })
        .on_action("getFunctionByName", |params, ctx| {
            log::info!(target: "aunic::lsp_analysis", "getFunctionByName action called");
            
            if let Some(uri) = params.get("uri").and_then(|u| u.as_str()) {
                if let Some(name) = params.get("name").and_then(|n| n.as_str()) {
                    if let Some(text) = ctx.documents.get(uri) {
                        if let Some(func_info) = parse_function_by_name(&text, name) {
                            log::info!(target: "aunic::lsp_analysis", "Found function: {}", name);
                            return Some(serde_json::to_value(func_info).unwrap());
                        }
                    }
                }
            }
            
            None
        })
        .on_action("getFunctionAtLine", |params, ctx| {
            log::info!(target: "aunic::lsp_analysis", "getFunctionAtLine action called");
            
            if let Some(uri) = params.get("uri").and_then(|u| u.as_str()) {
                if let Some(line) = params.get("line").and_then(|l| l.as_u64()) {
                    if let Some(text) = ctx.documents.get(uri) {
                        if let Some(func_info) = parse_function(&text, line as usize) {
                            log::info!(target: "aunic::lsp_analysis", "Found function at line {}: {}", line, func_info.name);
                            return Some(serde_json::to_value(func_info).unwrap());
                        }
                    }
                }
            }
            
            None
        })
        .on_action("ping", |_params, _ctx| {
            Some(serde_json::json!({
                "pong": true,
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "features": ["rust_function_parsing", "hover_analysis"]
            }))
        })
        .run();

    log::info!(target: "aunic::lsp_analysis", "Shutting down...");
}
