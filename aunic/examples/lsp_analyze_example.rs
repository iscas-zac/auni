use aunic::{LspServer, MultiFileAnalyzer, NotificationSender, VariableOccurrence, ToolDescriptor, ToolType};
use lsp_types::DocumentHighlight;
use std::sync::{Arc, Mutex, OnceLock};
use log::{Level, Metadata, Record};

static LSP_LOGGER: OnceLock<LspLogger> = OnceLock::new();

struct LspLogger {
    sender: Mutex<Option<aunic::NotificationSender>>,
}

impl LspLogger {
    fn new() -> Self {
        Self { sender: Mutex::new(None) }
    }
    
    fn set_sender(&self, sender: aunic::NotificationSender) {
        *self.sender.lock().unwrap() = Some(sender);
    }
}

impl log::Log for LspLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.target().starts_with("aunic::")
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let message = format!("[{}] {}", record.target(), record.args());
            
            if let Ok(sender_mutex) = self.sender.lock() {
                if let Some(sender) = sender_mutex.as_ref() {
                    let typ = match record.level() {
                        Level::Error => lsp_types::MessageType::ERROR,
                        Level::Warn => lsp_types::MessageType::WARNING,
                        Level::Info => lsp_types::MessageType::INFO,
                        Level::Debug | Level::Trace => lsp_types::MessageType::LOG,
                    };
                    let _ = sender.log_message(&message, typ);
                }
            }
        }
    }

    fn flush(&self) {}
}

fn init_lsp_logger() {
    let logger = LspLogger::new();
    log::set_max_level(log::LevelFilter::Debug);
    let _ = log::set_logger(LSP_LOGGER.get_or_init(|| logger));
}

fn set_logger_sender(sender: NotificationSender) {
    if let Some(logger) = LSP_LOGGER.get() {
        logger.set_sender(sender);
    }
}

fn main() {
    init_lsp_logger();
    
    eprintln!("[DEBUG] LSP server starting...");  // 直接输出到stderr
    
    let analyzer = Arc::new(Mutex::new(MultiFileAnalyzer::new()));

    LspServer::new()
        .register_tool(ToolDescriptor::new("lsp_analyze", env!("CARGO_PKG_VERSION"), ToolType::Inline))
        .on_start(|sender| {
            eprintln!("[DEBUG] on_start callback called");  // 直接输出到stderr
            set_logger_sender(sender);
            log::info!(target: "aunic::lsp_analyze", "LSP server started and logger initialized");
            eprintln!("[DEBUG] Logger sender set");  // 直接输出到stderr
        })
        .on_hover(|uri: &str, position: lsp_types::Position, documents: &dashmap::DashMap<String, String>| {
            log::info!(target: "aunic::lsp_analyze", "Hover request for: {} at line {}", uri, position.line + 1);

            if let Some(text) = documents.get(uri) {
                if uri.ends_with(".rs") {
                    let _line_number = (position.line + 1) as usize;
                    let lines: Vec<&str> = text.lines().collect();
                    
                    if let Some(line) = lines.get(position.line as usize) {
                        let column = position.character as usize;
                        
                        if let Some(var_name) = extract_variable_at_position(line, column) {
                            return Some(format!("**Variable**\n\n`{}`", var_name));
                        }
                    }
                }
            }
            
            log::info!(target: "aunic::lsp_analyze", "No analysis found at position");
            None
        })
        .on_document_highlight({
            let analyzer = analyzer.clone();
            move |uri: &str, position: lsp_types::Position, documents: &dashmap::DashMap<String, String>| {
                log::info!(target: "aunic::lsp_analyze", "Document highlight request for: {} at line {}", uri, position.line + 1);

                if !uri.ends_with(".rs") {
                    return None;
                }

                if let Some(text) = documents.get(uri) {
                    let mut analyzer = analyzer.lock().unwrap();
                    analyzer.add_file(uri.to_string(), text.clone());

                    let line_number = (position.line + 1) as usize;
                    let lines: Vec<&str> = text.lines().collect();
                    
                    if let Some(line) = lines.get(position.line as usize) {
                        let column = position.character as usize;
                        
                        if let Some(var_name) = extract_variable_at_position(line, column) {
                            let refs = analyzer.get_references(uri, line_number, column);
                            log::info!(target: "aunic::lsp_analyze", "Found {} refs for variable {}", refs.len(), var_name);
                            let highlights: Vec<DocumentHighlight> = refs
                                .into_iter()
                                .map(|r: VariableOccurrence| DocumentHighlight {
                                    range: lsp_types::Range {
                                        start: lsp_types::Position {
                                            line: (r.variable_id.line - 1) as u32,
                                            character: r.variable_id.column as u32,
                                        },
                                        end: lsp_types::Position {
                                            line: (r.variable_id.line - 1) as u32,
                                            character: (r.variable_id.column + r.variable_id.variable_name.len()) as u32,
                                        },
                                    },
                                    kind: Some(if r.is_definition {
                                        lsp_types::DocumentHighlightKind::WRITE
                                    } else {
                                        lsp_types::DocumentHighlightKind::TEXT
                                    }),
                                })
                                .collect();
                            
                            log::info!(target: "aunic::lsp_analyze", "Found {} highlights for variable {}", highlights.len(), var_name);
                            if !highlights.is_empty() {
                                return Some(highlights);
                            }
                        }
                    }
                }
                
                None
            }
        })
        .on_action("addFileToContext", {
            let analyzer = analyzer.clone();
            move |params: serde_json::Value, ctx: &aunic::ActionContext| {
                log::info!(target: "aunic::lsp_analyze", "addFileToContext action called");

                let uri = params.get("uri").and_then(|u| u.as_str()).unwrap_or("");
                
                if let Some(text) = ctx.documents.get(uri) {
                    let mut analyzer = analyzer.lock().unwrap();
                    analyzer.add_file(uri.to_string(), text.clone());
                    
                    log::info!(target: "aunic::lsp_analyze", "Added file to context: {}", uri);
                    
                    Some(serde_json::json!({
                        "success": true,
                        "message": format!("Added {} to analysis context", uri)
                    }))
                } else {
                    Some(serde_json::json!({
                        "success": false,
                        "message": format!("File {} not found in documents", uri)
                    }))
                }
            }
        })
        .on_action("getInlineCandidates", {
            let analyzer = analyzer.clone();
            move |_params: serde_json::Value, _ctx: &aunic::ActionContext| {
                log::info!(target: "aunic::lsp_analyze", "getInlineCandidates action called");
                
                let analyzer = analyzer.lock().unwrap();
                let candidates = analyzer.get_inline_candidates();
                
                Some(serde_json::json!({
                    "candidates": candidates
                }))
            }
        })
        .on_action("analyzeCrossFile", {
            let analyzer = analyzer.clone();
            move |_params: serde_json::Value, _ctx: &aunic::ActionContext| {
                log::info!(target: "aunic::lsp_analyze", "analyzeCrossFile action called");
                
                let analyzer = analyzer.lock().unwrap();
                let candidates = analyzer.get_inline_candidates();
                
                Some(serde_json::json!({
                    "inlineCandidates": candidates,
                    "message": format!("Found {} inline candidates", candidates.len())
                }))
            }
        })
        .on_action("getFileSymbols", {
            let analyzer = analyzer.clone();
            move |_params: serde_json::Value, _ctx: &aunic::ActionContext| {
                log::info!(target: "aunic::lsp_analyze", "getFileSymbols action called");
                
                let analyzer = analyzer.lock().unwrap();
                let files = analyzer.get_file_symbols();
                
                Some(serde_json::json!({
                    "files": files
                }))
            }
        })
        .run();
}

fn extract_variable_at_position(line: &str, column: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut start = column;
    let mut end = column;

    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        start -= 1;
    }

    while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
        end += 1;
    }

    if start < end {
        Some(chars[start..end].iter().collect())
    } else {
        None
    }
}
