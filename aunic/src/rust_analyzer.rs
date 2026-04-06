use syn::{ItemFn, FnArg, Pat, Type, ReturnType, Visibility};
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionParameter {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub name: String,
    pub visibility: String,
    pub is_async: bool,
    pub is_unsafe: bool,
    pub parameters: Vec<FunctionParameter>,
    pub return_type: Option<String>,
    pub body: String,
    pub start_line: usize,
    pub end_line: usize,
}

pub struct RustFunctionParser {
    source: String,
}

impl RustFunctionParser {
    pub fn new(source: String) -> Self {
        Self { source }
    }

    pub fn parse_function_at_line(&self, line_number: usize) -> Option<FunctionInfo> {
        let syntax = syn::parse_file(&self.source).ok()?;
        
        for item in syntax.items {
            if let syn::Item::Fn(func) = item {
                let func_start = func.sig.fn_token.span.start().line;
                let func_end = self.find_function_end(&func);
                
                if line_number >= func_start && line_number <= func_end {
                    return Some(self.extract_function_info(func));
                }
            }
        }
        None
    }

    pub fn parse_all_functions(&self) -> Vec<FunctionInfo> {
        let syntax = match syn::parse_file(&self.source) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        
        syntax.items
            .into_iter()
            .filter_map(|item| {
                if let syn::Item::Fn(func) = item {
                    Some(self.extract_function_info(func))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn parse_function_by_name(&self, name: &str) -> Option<FunctionInfo> {
        let syntax = syn::parse_file(&self.source).ok()?;
        
        for item in syntax.items {
            if let syn::Item::Fn(func) = item {
                if func.sig.ident == name {
                    return Some(self.extract_function_info(func));
                }
            }
        }
        None
    }

    fn find_function_end(&self, func: &ItemFn) -> usize {
        let start_line = func.sig.fn_token.span.start().line;
        let source_lines: Vec<&str> = self.source.lines().collect();
        
        let mut brace_count = 0;
        let mut found_open_brace = false;
        
        for (idx, line) in source_lines.iter().enumerate() {
            let current_line = idx + 1;
            
            if current_line < start_line {
                continue;
            }
            
            for ch in line.chars() {
                if ch == '{' {
                    brace_count += 1;
                    found_open_brace = true;
                } else if ch == '}' {
                    brace_count -= 1;
                    if found_open_brace && brace_count == 0 {
                        return current_line;
                    }
                }
            }
        }
        
        start_line
    }

    fn extract_function_info(&self, func: ItemFn) -> FunctionInfo {
        let name = func.sig.ident.to_string();
        
        let visibility = match &func.vis {
            Visibility::Public(_) => "pub".to_string(),
            Visibility::Restricted(restricted) => {
                format!("pub({})", restricted.path.segments.iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"))
            }
            Visibility::Inherited => "private".to_string(),
        };

        let is_async = func.sig.asyncness.is_some();
        let is_unsafe = func.sig.unsafety.is_some();

        let func_start = func.sig.fn_token.span.start().line;
        let func_end = self.find_function_end(&func);
        let body = self.extract_body_text(func_start, func_end);

        let parameters: Vec<FunctionParameter> = func.sig.inputs
            .into_iter()
            .filter_map(|arg| {
                if let FnArg::Typed(pat_type) = arg {
                    let name = match *pat_type.pat {
                        Pat::Ident(pat_ident) => pat_ident.ident.to_string(),
                        _ => "_".to_string(),
                    };
                    let ty = self.type_to_string(&pat_type.ty);
                    Some(FunctionParameter { name, ty })
                } else {
                    None
                }
            })
            .collect();

        let return_type = match func.sig.output {
            ReturnType::Default => None,
            ReturnType::Type(_, ty) => Some(self.type_to_string(&ty)),
        };

        FunctionInfo {
            name,
            visibility,
            is_async,
            is_unsafe,
            parameters,
            return_type,
            body,
            start_line: func_start,
            end_line: func_end,
        }
    }

    fn type_to_string(&self, ty: &Type) -> String {
        quote::quote!(#ty).to_string().replace(' ', "")
    }

    fn extract_body_text(&self, start_line: usize, end_line: usize) -> String {
        let source_lines: Vec<&str> = self.source.lines().collect();
        
        if start_line <= end_line && start_line > 0 && end_line <= source_lines.len() {
            source_lines[start_line - 1..end_line]
                .join("\n")
        } else {
            String::new()
        }
    }
}

pub fn parse_function(source: &str, line_number: usize) -> Option<FunctionInfo> {
    let parser = RustFunctionParser::new(source.to_string());
    parser.parse_function_at_line(line_number)
}

pub fn parse_all_functions(source: &str) -> Vec<FunctionInfo> {
    let parser = RustFunctionParser::new(source.to_string());
    parser.parse_all_functions()
}

pub fn parse_function_by_name(source: &str, name: &str) -> Option<FunctionInfo> {
    let parser = RustFunctionParser::new(source.to_string());
    parser.parse_function_by_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_function() {
        let source = r#"
fn hello_world() {
    println!("Hello, world!");
}
"#;
        let parser = RustFunctionParser::new(source.to_string());
        let funcs = parser.parse_all_functions();
        
        assert_eq!(funcs.len(), 1);
        assert_eq!(funcs[0].name, "hello_world");
        assert_eq!(funcs[0].visibility, "private");
        assert!(!funcs[0].is_async);
    }

    #[test]
    fn test_parse_async_function() {
        let source = r#"
pub async fn fetch_data(url: String) -> Result<String, Error> {
    // implementation
}
"#;
        let parser = RustFunctionParser::new(source.to_string());
        let funcs = parser.parse_all_functions();
        
        assert_eq!(funcs.len(), 1);
        assert_eq!(funcs[0].name, "fetch_data");
        assert_eq!(funcs[0].visibility, "pub");
        assert!(funcs[0].is_async);
        assert_eq!(funcs[0].parameters.len(), 1);
        assert_eq!(funcs[0].parameters[0].name, "url");
    }
}
