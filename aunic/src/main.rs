use lsp_server::{Connection, Message, Request, Response};
use lsp_types::*;

fn main() {
    println!("正在启动LSP服务器...");
    // 初始化LSP连接
    let (connection, io_threads) = Connection::stdio();
    println!("LSP连接初始化完成，IO线程已启动");

    println!("进入主循环，等待请求...");
    // 主循环，处理请求
    for msg in &connection.receiver {
        println!("收到消息: {:?}", msg);
        match msg {
            Message::Request(req) => {
                println!("收到请求: {} (ID: {:?})", req.method, req.id);
                if req.method == "initialize" {
                    handle_initialize(req, &connection);
                } else if connection.handle_shutdown(&req).is_ok() {
                    println!("收到关闭请求，正在退出...");
                    break;
                } else {
                    handle_request(req, &connection);
                }
            }
            Message::Response(_resp) => {
                println!("收到响应");
                // 处理来自客户端的响应（如果需要）
            }
            Message::Notification(notif) => {
                println!("收到通知: {}", notif.method);
                // 处理通知（如文本变更）
            }
        }
    }

    println!("主循环结束，等待IO线程结束...");
    // 等待IO线程结束
    io_threads.join().unwrap();
    println!("LSP服务器已退出");
}

fn handle_initialize(req: Request, connection: &Connection) {
    let id = req.id;
    let params: InitializeParams = serde_json::from_value(req.params).unwrap();
    println!("初始化参数: {:?}", params);
    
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
    println!("LSP服务器初始化完成");
}

fn handle_request(req: Request, connection: &Connection) {
    match req.method.as_str() {
        "textDocument/hover" => {
            handle_hover(req, connection);
        }
        _ => {
            // 处理其他请求
            let id = req.id;
            let resp = Response {
                id,
                result: None,
                error: Some(lsp_server::ResponseError {
                    code: lsp_server::ErrorCode::MethodNotFound as i32,
                    message: "Method not found".to_string(),
                    data: None,
                }),
            };
            connection.sender.send(Message::Response(resp)).unwrap();
        }
    }
}

fn handle_hover(req: Request, connection: &Connection) {
    let id = req.id;
    let _params: HoverParams = serde_json::from_value(req.params).unwrap();
    
    // 简单的hover实现，返回固定的信息
    let hover = Hover {
        contents: HoverContents::Scalar(MarkedString::String("这是一个简单的LSP服务器示例".to_string())),
        range: None,
    };
    
    let resp = Response {
        id,
        result: Some(serde_json::to_value(hover).unwrap()),
        error: None,
    };
    
    connection.sender.send(Message::Response(resp)).unwrap();
}
