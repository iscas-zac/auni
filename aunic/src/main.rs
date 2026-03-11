use lsp_server::{Connection, Message, Request, Response};
use lsp_types::*;
use std::env;
use std::net::TcpListener;
use std::io::{Read, Write};
use std::thread;
use std::sync::Arc;

mod logger;
use logger::{init_logger, AunicLogger};

fn handle_client(mut stream: std::net::TcpStream, logger: Arc<AunicLogger>, port: u16) {
    let peer_addr = stream.peer_addr().unwrap_or_else(|_| "unknown".parse().unwrap());
    log::info!(target: "aunic::connection", "New client connected from: {} on port {}", peer_addr, port);
    
    loop {
        // 读取Content-Length头
        let mut header = String::new();
        let mut byte = [0u8; 1];
        
        loop {
            match stream.read(&mut byte) {
                Ok(0) => {
                    log::info!(target: "aunic::connection", "Client disconnected: {} from port {}", peer_addr, port);
                    return;
                }
                Ok(_) => {
                    header.push(byte[0] as char);
                    if header.ends_with("\r\n\r\n") {
                        break;
                    }
                }
                Err(e) => {
                    log::error!(target: "aunic::connection", "Error reading header from {}: {}", peer_addr, e);
                    return;
                }
            }
        }
        
        // 解析Content-Length
        let content_length = header.lines()
            .find(|line| line.starts_with("Content-Length:"))
            .and_then(|line| line.split(':').nth(1))
            .and_then(|len| len.trim().parse::<usize>().ok())
            .unwrap_or(0);
        
        if content_length == 0 {
            continue;
        }
        
        // 读取消息内容
        let mut content = vec![0u8; content_length];
        match stream.read_exact(&mut content) {
            Ok(_) => {
                let message = String::from_utf8_lossy(&content);
                
                // 解析JSON-RPC消息
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&message) {
                    if let Some(method) = json.get("method").and_then(|m| m.as_str()) {
                        log::debug!(target: "aunic::message", 
                            "Received message on port {} from {} - Method: {}, Content: {}", 
                            port, peer_addr, method, message);
                        
                        match method {
                            "initialize" => {
                                let response = serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "id": json.get("id"),
                                    "result": {
                                        "capabilities": {
                                            "hoverProvider": true
                                        }
                                    }
                                });
                                log::debug!(target: "aunic::message", 
                                    "Sending response on port {} to {}: {}", 
                                    port, peer_addr, response);
                                send_response(&mut stream, &response);
                                
                                // 发送反馈信息
                                let feedback = serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "method": "aunic/feedback",
                                    "params": {
                                        "message": "Aunic服务器已成功连接！端口: ".to_owned() + &port.to_string(),
                                        "timestamp": chrono::Utc::now().to_rfc3339()
                                    }
                                });
                                log::debug!(target: "aunic::message", 
                                    "Sending feedback on port {} to {}: {}", 
                                    port, peer_addr, feedback);
                                send_response(&mut stream, &feedback);
                            }
                            "textDocument/didChange" => {
                                log::info!(target: "aunic::message", 
                                    "Received textDocument/didChange on port {} from {} - Params: {:?}", 
                                    port, peer_addr, json.get("params"));
                                
                                // 发送编辑位置反馈
                                let feedback = serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "method": "aunic/feedback",
                                    "params": {
                                        "message": "收到编辑位置信息！端口: ".to_owned() + &port.to_string(),
                                        "type": "edit_position",
                                        "timestamp": chrono::Utc::now().to_rfc3339(),
                                        "data": json.get("params")
                                    }
                                });
                                log::debug!(target: "aunic::message", 
                                    "Sending edit position feedback on port {} to {}: {}", 
                                    port, peer_addr, feedback);
                                send_response(&mut stream, &feedback);
                            }
                            "shutdown" => {
                                let response = serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "id": json.get("id"),
                                    "result": null
                                });
                                log::debug!(target: "aunic::message", 
                                    "Sending shutdown response on port {} to {}: {}", 
                                    port, peer_addr, response);
                                send_response(&mut stream, &response);
                            }
                            "exit" => {
                                log::info!(target: "aunic::message", 
                                    "Received exit notification on port {} from {}", 
                                    port, peer_addr);
                                return;
                            }
                            _ => {
                                log::warn!(target: "aunic::message", 
                                    "Unknown method on port {} from {}: {}", 
                                    port, peer_addr, method);
                            }
                        }
                    }
                }
            }
            Err(e) => {
                log::error!(target: "aunic::connection", 
                    "Error reading content from {} on port {}: {}", 
                    peer_addr, port, e);
                return;
            }
        }
    }
}

fn send_response(stream: &mut std::net::TcpStream, response: &serde_json::Value) {
    let content = response.to_string();
    let content_length = content.len();
    let header = format!("Content-Length: {}\r\n\r\n", content_length);
    let data = format!("{}{}", header, content);
    
    log::info!(target: "aunic::message", "Sending response - Content-Length: {}, Content: {}", content_length, content);
    
    if let Err(e) = stream.write_all(data.as_bytes()) {
        log::error!(target: "aunic::message", "Error sending response: {}", e);
    }
}

fn run_tcp_server(port: u16, logger: Arc<AunicLogger>) {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", port)).expect("Failed to bind to port");
    let actual_port = listener.local_addr().unwrap().port();
    
    // 设置日志中的端口号
    logger.set_port(actual_port);
    
    log::info!(target: "aunic::server", "Aunic TCP server started on port: {}", actual_port);
    log::info!(target: "aunic::server", "Server listening on 127.0.0.1:{}", actual_port);
    
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let logger_clone = Arc::clone(&logger);
                let port = actual_port;
                thread::spawn(move || {
                    handle_client(stream, logger_clone, port);
                });
            }
            Err(e) => {
                log::error!(target: "aunic::server", "Error accepting connection: {}", e);
            }
        }
    }
}

fn run_stdio_server() {
    log::info!(target: "aunic::server", "Starting Aunic server in stdio mode");
    
    // 初始化LSP连接
    let (connection, io_threads) = Connection::stdio();

    // 主循环，处理请求
    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                log::debug!(target: "aunic::message", "Received request: {}", req.method);
                
                if req.method == "initialize" {
                    // 构建初始化响应
                    let id = req.id;
                    let result = serde_json::to_value(InitializeResult {
                        capabilities: ServerCapabilities {
                            hover_provider: Some(HoverProviderCapability::Simple(true)),
                            ..ServerCapabilities::default()
                        },
                        ..InitializeResult::default()
                    }).unwrap();
                    
                    let resp = Response {
                        id,
                        result: Some(result),
                        error: None,
                    };
                    
                    log::debug!(target: "aunic::message", "Sending initialize response");
                    connection.sender.send(Message::Response(resp)).unwrap();
                } else if req.method == "textDocument/hover" {
                    // 处理hover请求
                    let id = req.id;
                    let hover = Hover {
                        contents: HoverContents::Scalar(MarkedString::String("这是一个简单的LSP服务器示例".to_string())),
                        range: None,
                    };
                    
                    let resp = Response {
                        id,
                        result: serde_json::to_value(hover).ok(),
                        error: None,
                    };
                    
                    log::debug!(target: "aunic::message", "Sending hover response");
                    let _ = connection.sender.send(Message::Response(resp));
                } else if req.method == "ping" {
                    // 处理ping请求，返回pong响应
                    let id = req.id;
                    let pong_response = serde_json::json!({
                        "result": "Pong from Rust server!"
                    });
                    
                    let resp = Response {
                        id,
                        result: Some(pong_response),
                        error: None,
                    };
                    
                    log::debug!(target: "aunic::message", "Sending ping response");
                    connection.sender.send(Message::Response(resp)).unwrap();
                } else if req.method == "shutdown" {
                    // 处理shutdown请求
                    let id = req.id;
                    let resp = Response {
                        id,
                        result: Some(serde_json::Value::Null),
                        error: None,
                    };
                    
                    log::debug!(target: "aunic::message", "Sending shutdown response");
                    connection.sender.send(Message::Response(resp)).unwrap();
                } else if req.method == "exit" {
                    // 处理exit通知
                    log::info!(target: "aunic::server", "Received exit request, shutting down");
                    break;
                }
            }
            Message::Notification(notif) => {
                log::debug!(target: "aunic::message", "Received notification: {}", notif.method);
                
                if notif.method == "exit" {
                    // 处理exit通知
                    // 关闭连接，确保IO线程能够结束
                    log::info!(target: "aunic::server", "Received exit notification, shutting down");
                    drop(connection);
                    break;
                } else if notif.method == "textDocument/didChange" {
                    // 处理textDocument/didChange通知
                    log::info!(target: "aunic::message", 
                        "Received textDocument/didChange notification - Params: {:?}", 
                        notif.params);
                }
            }
            _ => {}
        }
    }

    // 等待IO线程结束
    let _ = io_threads.join();
    log::info!(target: "aunic::server", "Aunic server stopped");
}

fn main() {
    // 初始化日志系统
    init_logger();
    let logger = Arc::new(AunicLogger::new());
    
    log::info!(target: "aunic::server", "Aunic LSP Server starting...");
    
    let args: Vec<String> = env::args().collect();
    
    if args.len() > 1 && args[1] == "--tcp" {
        let port = args.get(2)
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(0); // 0表示自动分配端口
        run_tcp_server(port, logger);
    } else {
        run_stdio_server();
    }
}
