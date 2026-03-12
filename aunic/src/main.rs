use lsp_server::{Connection, Message, Response, Notification, ErrorCode};
use lsp_types::*;

mod logger;
use logger::{init_logger, AunicLogger};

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
                            // 添加自定义命令支持
                            execute_command_provider: Some(ExecuteCommandOptions {
                                commands: vec!["aunic.testCommand".to_string()],
                                work_done_progress_options: Default::default(),
                            }),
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
                    
                    // 发送连接成功的通知
                    let notification = Notification {
                        method: "aunic/connected".to_string(),
                        params: serde_json::json!({
                            "message": "Aunic服务器已成功连接！",
                            "timestamp": chrono::Utc::now().to_rfc3339()
                        }),
                    };
                    
                    log::debug!(target: "aunic::message", "Sending connected notification");
                    connection.sender.send(Message::Notification(notification)).unwrap();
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
                } else if req.method == "workspace/executeCommand" {
                    // 处理自定义命令
                    let id = req.id;
                    
                    // 解析命令参数
                    if let Ok(params) = serde_json::from_value::<ExecuteCommandParams>(req.params.clone()) {
                        if params.command == "aunic.testCommand" {
                            // 执行测试命令，返回一段文字
                            let result = serde_json::json!({
                                "message": "Hello from Aunic server! This is a test message."
                            });
                            
                            let resp = Response {
                                id,
                                result: Some(result),
                                error: None,
                            };
                            
                            log::debug!(target: "aunic::message", "Sending test command response");
                            connection.sender.send(Message::Response(resp)).unwrap();
                            continue;
                        }
                    }
                    
                    // 未知命令
                    let resp = Response {
                        id,
                        result: None,
                        error: Some(lsp_server::ResponseError {
                            code: ErrorCode::MethodNotFound as i32,
                            message: "Command not found".to_string(),
                            data: None,
                        }),
                    };
                    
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
    let _logger = AunicLogger::new();
    
    log::info!(target: "aunic::server", "Aunic LSP Server starting...");
    
    // 直接运行stdio服务器，不再支持TCP模式
    run_stdio_server();
}
