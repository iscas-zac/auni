use aunic::{init_logger, LspServer, ToolDescriptor, ToolType};
use lsp_types::{Position, Location, Url};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct CursorPositionParams {
    uri: String,
    position: Position,
}

#[derive(Debug, Serialize, Deserialize)]
struct HighlightWordParams {
    word: String,
}

fn find_word_at_position(content: &str, position: Position) -> Option<String> {
    let lines: Vec<&str> = content.lines().collect();
    if position.line as usize >= lines.len() {
        return None;
    }
    
    let line = lines[position.line as usize];
    let char_pos = position.character as usize;
    
    if char_pos >= line.len() {
        return None;
    }
    
    let start = line[..char_pos].rfind(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|i| i + 1)
        .unwrap_or(0);
    
    let end = line[char_pos..].find(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|i| char_pos + i)
        .unwrap_or(line.len());
    
    if start >= end {
        return None;
    }
    
    Some(line[start..end].to_string())
}

fn find_all_occurrences(content: &str, word: &str, uri: &str) -> Vec<Location> {
    let mut locations = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    
    for (line_idx, line) in lines.iter().enumerate() {
        let mut char_idx = 0;
        while char_idx < line.len() {
            if let Some(pos) = line[char_idx..].find(word) {
                let absolute_pos = char_idx + pos;
                
                // Check word boundaries
                let before_ok = if absolute_pos > 0 {
                    let before_char = line.chars().nth(absolute_pos - 1);
                    before_char.map_or(true, |c| !c.is_alphanumeric() && c != '_')
                } else {
                    true
                };
                
                let after_pos = absolute_pos + word.len();
                let after_ok = if after_pos < line.len() {
                    let after_char = line.chars().nth(after_pos);
                    after_char.map_or(true, |c| !c.is_alphanumeric() && c != '_')
                } else {
                    true
                };
                
                if before_ok && after_ok {
                    locations.push(Location {
                        uri: Url::parse(uri).unwrap(),
                        range: lsp_types::Range {
                            start: Position {
                                line: line_idx as u32,
                                character: absolute_pos as u32,
                            },
                            end: Position {
                                line: line_idx as u32,
                                character: (absolute_pos + word.len()) as u32,
                            },
                        },
                    });
                }
                
                char_idx = absolute_pos + word.len();
            } else {
                break;
            }
        }
    }
    
    locations
}

fn process_word(word: &str) -> String {
    if word.ends_with('y') {
        word[..word.len()-1].to_string()
    } else {
        word.to_string()
    }
}

fn main() {
    let log_path = std::path::PathBuf::from("/home/zhangchi/auni/auni_pixi/aunic/core/logs/location_example.log");
    init_logger(false, Some(log_path));
    
    LspServer::new()
        .register_tool(ToolDescriptor::new("location", env!("CARGO_PKG_VERSION"), ToolType::Inline))
        .on_hover(move |uri, position, docs| {
            if let Some(content) = docs.get(uri) {
                let content_str: &String = &*content;
                if let Some(word) = find_word_at_position(content_str, position) {
                    return Some(format!("Word: {}", word));
                }
            }
            
            Some("42".to_string())
        })
        .on_definition(move |uri, position, docs| {
            log::info!(target: "location_example", "Definition request at {:?} in {}", position, uri);
            
            let mut all_locations = Vec::new();
            
            if let Some(content) = docs.get(uri) {
                let content_str: &String = &*content;
                if let Some(word) = find_word_at_position(content_str, position) {
                    log::info!(target: "location_example", "Found word: {}", word);
                    
                    // Search in all open documents
                    for entry in docs.iter() {
                        let doc_uri = entry.key();
                        let doc_content = entry.value();
                        
                        let locations = find_all_occurrences(doc_content, &word, doc_uri);
                        log::info!(target: "location_example", "Found {} occurrences in {}", locations.len(), doc_uri);
                        
                        all_locations.extend(locations);
                    }
                }
            }
            
            log::info!(target: "location_example", "Returning {} total locations", all_locations.len());
            all_locations
        })
        .on_action("cursorPositionChanged", move |params, ctx| {
            log::info!(target: "location_example", "Received cursorPositionChanged: {:?}", params);
            
            if let Ok(cursor_params) = serde_json::from_value::<CursorPositionParams>(params) {
                if let Some(content) = ctx.documents.get(&cursor_params.uri) {
                    let content_str: &String = &*content;
                    if let Some(word) = find_word_at_position(content_str, cursor_params.position) {
                        let processed_word = process_word(&word);
                        log::info!(target: "location_example", "Word: {}, Processed: {}", word, processed_word);
                        
                        return Some(serde_json::to_value(HighlightWordParams {
                            word: processed_word,
                        }).unwrap());
                    }
                }
            }
            
            None
        })
        .run();
}
