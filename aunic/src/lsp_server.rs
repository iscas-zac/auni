use lsp_server::{Connection, Message, Response, Notification};
use lsp_types::*;
use dashmap::DashMap;
use std::sync::Arc;
use std::collections::HashMap;

pub struct ActionContext {
    pub documents: Arc<DashMap<String, String>>,
}

pub type ActionHandler = Box<dyn Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send>;

pub struct LspServer {
    documents: Arc<DashMap<String, String>>,
    actions: HashMap<String, ActionHandler>,
    custom_capabilities: Vec<String>,
}

impl LspServer {
    pub fn new() -> Self {
        Self {
            documents: Arc::new(DashMap::new()),
            actions: HashMap::new(),
            custom_capabilities: Vec::new(),
        }
    }

    pub fn on_hover<F>(mut self, handler: F) -> Self
    where
        F: Fn(&str, Position, &DashMap<String, String>) -> Option<String> + Send + 'static,
    {
        self.actions.insert("textDocument/hover".to_string(), Box::new(move |params, ctx| {
            if let Ok(hover_params) = serde_json::from_value::<HoverParams>(params) {
                let uri = hover_params.text_document_position_params.text_document.uri.to_string();
                let position = hover_params.text_document_position_params.position;
                
                if let Some(result) = handler(&uri, position, &ctx.documents) {
                    let hover = Hover {
                        contents: HoverContents::Markup(MarkupContent {
                            kind: MarkupKind::PlainText,
                            value: result,
                        }),
                        range: None,
                    };
                    return serde_json::to_value(hover).ok();
                }
            }
            None
        }));
        self
    }

    pub fn on_action<F>(mut self, action_name: &str, handler: F) -> Self
    where
        F: Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send + 'static,
    {
        let full_name = format!("aunic/{}", action_name);
        self.custom_capabilities.push(full_name.clone());
        self.actions.insert(full_name, Box::new(handler));
        self
    }

    pub fn run(self) {
        log::info!(target: "aunic::lsp_server", "Starting LSP server in stdio mode");

        let (connection, io_threads) = Connection::stdio();
        let documents = self.documents.clone();
        let actions = self.actions;
        let custom_capabilities = self.custom_capabilities;

        for msg in &connection.receiver {
            match msg {
                Message::Request(req) => {
                    log::debug!(target: "aunic::lsp_server", "Received request: {}", req.method);

                    match req.method.as_str() {
                        "initialize" => {
                            Self::handle_initialize(&connection, &req, &custom_capabilities);
                        }
                        "shutdown" => {
                            Self::handle_shutdown(&connection, &req);
                        }
                        "exit" => {
                            break;
                        }
                        method => {
                            let action_name = if method == "workspace/executeCommand" {
                                req.params.get("command").and_then(|c| c.as_str())
                            } else {
                                Some(method)
                            };

                            if let Some(name) = action_name {
                                if let Some(handler) = actions.get(name) {
                                    let ctx = ActionContext {
                                        documents: documents.clone(),
                                    };
                                    
                                    let params = if method == "workspace/executeCommand" {
                                        req.params.get("arguments")
                                            .and_then(|a| a.as_array())
                                            .and_then(|a| a.first().cloned())
                                            .unwrap_or_else(|| serde_json::json!({}))
                                    } else {
                                        req.params.clone()
                                    };
                                    
                                    let result = handler(params, &ctx);
                                    let resp = Response {
                                        id: req.id.clone(),
                                        result,
                                        error: None,
                                    };
                                    let _ = connection.sender.send(Message::Response(resp));
                                } else {
                                    log::debug!(target: "aunic::lsp_server", "Unhandled request: {}", method);
                                }
                            }
                        }
                    }
                }
                Message::Notification(notif) => {
                    log::debug!(target: "aunic::lsp_server", "Received notification: {}", notif.method);

                    match notif.method.as_str() {
                        "textDocument/didOpen" => {
                            Self::handle_did_open(&notif, &documents);
                        }
                        "textDocument/didChange" => {
                            Self::handle_did_change(&notif, &documents);
                        }
                        "exit" => {
                            break;
                        }
                        _ => {}
                    }
                }
                Message::Response(resp) => {
                    log::debug!(target: "aunic::lsp_server", "Received response: id={:?}", resp.id);
                }
            }
        }

        log::info!(target: "aunic::lsp_server", "Shutting down LSP server");
        drop(connection);
        let _ = io_threads.join();
    }

    fn handle_initialize(connection: &Connection, req: &lsp_server::Request, custom_capabilities: &[String]) {
        let id = req.id.clone();
        
        let commands = custom_capabilities.to_vec();
        
        let result = serde_json::to_value(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                execute_command_provider: if !commands.is_empty() {
                    Some(ExecuteCommandOptions {
                        commands,
                        work_done_progress_options: Default::default(),
                    })
                } else {
                    None
                },
                ..ServerCapabilities::default()
            },
            ..InitializeResult::default()
        }).unwrap();

        let resp = Response {
            id,
            result: Some(result),
            error: None,
        };

        log::debug!(target: "aunic::lsp_server", "Sending initialize response");
        let _ = connection.sender.send(Message::Response(resp));

        let notification = Notification {
            method: "aunic/connected".to_string(),
            params: serde_json::json!({
                "message": "Aunic server connected",
                "timestamp": chrono::Utc::now().to_rfc3339()
            }),
        };
        let _ = connection.sender.send(Message::Notification(notification));
    }

    fn handle_did_open(notif: &Notification, documents: &DashMap<String, String>) {
        if let Ok(params) = serde_json::from_value::<DidOpenTextDocumentParams>(notif.params.clone()) {
            let uri = params.text_document.uri.to_string();
            let text_len = params.text_document.text.len();
            documents.insert(uri.clone(), params.text_document.text);
            log::info!(target: "aunic::lsp_server", "Document opened: {} ({} bytes)", uri, text_len);
        }
    }

    fn handle_did_change(notif: &Notification, documents: &DashMap<String, String>) {
        if let Ok(params) = serde_json::from_value::<DidChangeTextDocumentParams>(notif.params.clone()) {
            let uri = params.text_document.uri.to_string();
            if let Some(content_changes) = params.content_changes.first() {
                let text_len = content_changes.text.len();
                documents.insert(uri.clone(), content_changes.text.clone());
                log::info!(target: "aunic::lsp_server", "Document changed: {} ({} bytes)", uri, text_len);
            }
        }
    }

    fn handle_shutdown(connection: &Connection, req: &lsp_server::Request) {
        let id = req.id.clone();
        let resp = Response {
            id,
            result: Some(serde_json::Value::Null),
            error: None,
        };
        let _ = connection.sender.send(Message::Response(resp));
    }
}

impl Default for LspServer {
    fn default() -> Self {
        Self::new()
    }
}

pub fn run_stdio_server() {
    log::info!(target: "aunic::lsp_server", "Starting Aunic server in stdio mode");

    let (connection, io_threads) = Connection::stdio();

    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                log::debug!(target: "aunic::lsp_server", "Received request: {}", req.method);

                if req.method == "initialize" {
                    let id = req.id.clone();
                    let result = serde_json::to_value(InitializeResult {
                        capabilities: ServerCapabilities {
                            hover_provider: Some(HoverProviderCapability::Simple(true)),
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

                    let _ = connection.sender.send(Message::Response(resp));

                    let notification = Notification {
                        method: "aunic/connected".to_string(),
                        params: serde_json::json!({
                            "message": "Aunic服务器已成功连接！",
                            "timestamp": chrono::Utc::now().to_rfc3339()
                        }),
                    };

                    let _ = connection.sender.send(Message::Notification(notification));
                } else if req.method == "textDocument/hover" {
                    let id = req.id.clone();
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
                } else if req.method == "shutdown" {
                    let id = req.id.clone();
                    let resp = Response {
                        id,
                        result: Some(serde_json::Value::Null),
                        error: None,
                    };
                    let _ = connection.sender.send(Message::Response(resp));
                } else if req.method == "exit" {
                    break;
                }
            }
            Message::Notification(notif) => {
                if notif.method == "exit" {
                    break;
                }
            }
            _ => {}
        }
    }

    let _ = io_threads.join();
    log::info!(target: "aunic::lsp_server", "Aunic server stopped");
}
