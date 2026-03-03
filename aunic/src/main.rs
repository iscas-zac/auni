use lsp_server::{Connection, Message, Request, Response};
use lsp_types::*;

fn main() {
    // 初始化LSP连接
    let (connection, io_threads) = Connection::stdio();

    // 主循环，处理请求
    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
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
                    
                    connection.sender.send(Message::Response(resp)).unwrap();
                } else if req.method == "shutdown" {
                    // 处理shutdown请求
                    let id = req.id;
                    let resp = Response {
                        id,
                        result: Some(serde_json::Value::Null),
                        error: None,
                    };
                    
                    connection.sender.send(Message::Response(resp)).unwrap();
                } else if req.method == "exit" {
                    // 处理exit通知
                    break;
                }
            }
            Message::Notification(notif) => {
                if notif.method == "exit" {
                    // 处理exit通知
                    // 关闭连接，确保IO线程能够结束
                    drop(connection);
                    break;
                }
            }
            _ => {}
        }
    }

    // 等待IO线程结束
    let _ = io_threads.join();
}
