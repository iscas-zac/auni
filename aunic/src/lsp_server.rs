use lsp_server::{Connection, Message, Response, Notification};
use lsp_types::*;
use dashmap::DashMap;
use std::sync::Arc;
use std::collections::HashMap;
use crossbeam_channel::Sender;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct ActionContext {
    pub documents: Arc<DashMap<String, String>>,
}

pub type ActionHandler = Box<dyn Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send>;

pub type DocumentHighlightHandler = Box<dyn Fn(&str, Position, &DashMap<String, String>) -> Option<Vec<DocumentHighlight>> + Send + 'static>;

pub struct NotificationSender {
    sender: Sender<Message>,
}

impl NotificationSender {
    pub fn send(&self, msg: Message) -> Result<(), ()> {
        self.sender.send(msg).map_err(|_| ())
    }
    
    pub fn log_message(&self, message: &str, typ: MessageType) -> Result<(), ()> {
        let params = LogMessageParams {
            typ,
            message: message.to_string(),
        };
        
        let notification = Notification {
            method: "window/logMessage".to_string(),
            params: serde_json::to_value(params).map_err(|_| ())?,
        };
        
        self.sender.send(Message::Notification(notification)).map_err(|_| ())
    }
}

pub type OnStartHandler = Box<dyn Fn(NotificationSender) + Send + 'static>;

pub struct LspServer {
    documents: Arc<DashMap<String, String>>,
    actions: HashMap<String, ActionHandler>,
    custom_capabilities: Vec<String>,
    document_highlight_handler: Option<DocumentHighlightHandler>,
    on_start_handler: Option<OnStartHandler>,
}

impl LspServer {
    pub fn new() -> Self {
        Self {
            documents: Arc::new(DashMap::new()),
            actions: HashMap::new(),
            custom_capabilities: Vec::new(),
            document_highlight_handler: None,
            on_start_handler: None,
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

    pub fn on_definition<F>(mut self, handler: F) -> Self
    where
        F: Fn(&str, Position, &DashMap<String, String>) -> Vec<Location> + Send + 'static,
    {
        self.actions.insert("textDocument/definition".to_string(), Box::new(move |params, ctx| {
            if let Ok(definition_params) = serde_json::from_value::<GotoDefinitionParams>(params) {
                let uri = definition_params.text_document_position_params.text_document.uri.to_string();
                let position = definition_params.text_document_position_params.position;

                let locations = handler(&uri, position, &ctx.documents);
                if !locations.is_empty() {
                    return serde_json::to_value(locations).ok();
                }
            }
            Some(serde_json::Value::Null)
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

    pub fn on_document_highlight<F>(mut self, handler: F) -> Self
    where
        F: Fn(&str, Position, &DashMap<String, String>) -> Option<Vec<DocumentHighlight>> + Send + 'static,
    {
        self.document_highlight_handler = Some(Box::new(handler));
        self
    }

    pub fn on_start<F>(mut self, handler: F) -> Self
    where
        F: Fn(NotificationSender) + Send + 'static,
    {
        self.on_start_handler = Some(Box::new(handler));
        self
    }

    pub fn run_with_outbound_thread<E: Clone + serde::Serialize + Send + 'static, F>(self, outbound_rx: tokio::sync::broadcast::Receiver<E>, make_handler: F)
    where
        F: FnOnce() -> Box<dyn Fn(&NotificationSender, serde_json::Value) + Send + 'static>,
    {
        let (connection, io_threads) = Connection::stdio();
        let documents = self.documents.clone();
        let actions = self.actions;
        let custom_capabilities = self.custom_capabilities;
        let handler = make_handler();

        let sender = Arc::new(NotificationSender { sender: connection.sender.clone() });
        
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let shutdown_flag_clone = shutdown_flag.clone();

        log::info!(target: "aunic::lsp_server", "Starting outbound thread...");
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let mut broadcast_rx = outbound_rx;
                let sender_clone = sender.clone();
                loop {
                    if shutdown_flag_clone.load(Ordering::SeqCst) {
                        log::info!(target: "aunic::lsp_server", "Outbound thread received shutdown signal");
                        break;
                    }
                    
                    tokio::select! {
                        result = broadcast_rx.recv() => {
                            match result {
                                Ok(event) => {
                                    let value = serde_json::to_value(event).unwrap();
                                    log::info!(target: "aunic::lsp_server", "Received outbound event: {:?}", value);
                                    handler(&NotificationSender { sender: sender_clone.sender.clone() }, value);
                                }
                                Err(_) => break,
                            }
                        }
                        _ = tokio::time::sleep(tokio::time::Duration::from_millis(100)) => {
                            // Check shutdown flag periodically
                        }
                    }
                }
            });
        });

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
                            shutdown_flag.store(true, Ordering::SeqCst);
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

    pub fn run(self) {
        log::info!(target: "aunic::lsp_server", "Starting LSP server in stdio mode");

        let (connection, io_threads) = Connection::stdio();
        let documents = self.documents.clone();
        let actions = self.actions;
        let custom_capabilities = self.custom_capabilities;
        let document_highlight_handler = self.document_highlight_handler;
        let on_start_handler = self.on_start_handler;

        if let Some(handler) = on_start_handler {
            let sender = NotificationSender { sender: connection.sender.clone() };
            handler(sender);
        }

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
                        "textDocument/documentHighlight" => {
                            if let Some(ref handler) = document_highlight_handler {
                                if let Ok(highlight_params) = serde_json::from_value::<DocumentHighlightParams>(req.params.clone()) {
                                    let uri = highlight_params.text_document_position_params.text_document.uri.to_string();
                                    let position = highlight_params.text_document_position_params.position;
                                    
                                    if let Some(highlights) = handler(&uri, position, &documents) {
                                        let resp = Response {
                                            id: req.id.clone(),
                                            result: Some(serde_json::to_value(highlights).unwrap()),
                                            error: None,
                                        };
                                        let _ = connection.sender.send(Message::Response(resp));
                                    } else {
                                        let resp = Response {
                                            id: req.id.clone(),
                                            result: Some(serde_json::Value::Null),
                                            error: None,
                                        };
                                        let _ = connection.sender.send(Message::Response(resp));
                                    }
                                }
                            }
                        }
                        "exit" => {
                            break;
                        }
                        method => {
                            log::info!(target: "aunic::lsp_server", "Received request: {}", method);
                            
                            let action_name = if method == "workspace/executeCommand" {
                                req.params.get("command").and_then(|c| c.as_str())
                            } else {
                                Some(method)
                            };

                            if let Some(name) = action_name {
                                log::info!(target: "aunic::lsp_server", "Looking for handler: {}", name);
                                
                                if let Some(handler) = actions.get(name) {
                                    log::info!(target: "aunic::lsp_server", "Found handler for: {}", name);
                                    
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

                                    log::info!(target: "aunic::lsp_server", "Executing handler with params: {:?}", params);

                                    let result = handler(params, &ctx);
                                    log::info!(target: "aunic::lsp_server", "Handler result: {:?}", result);
                                    
                                    let resp = Response {
                                        id: req.id.clone(),
                                        result: result.or(Some(serde_json::Value::Null)),
                                        error: None,
                                    };
                                    let _ = connection.sender.send(Message::Response(resp));
                                } else {
                                    log::warn!(target: "aunic::lsp_server", "No handler found for: {}", method);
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
        log::info!(target: "aunic::lsp_server", "Handling initialize request");
        
        let id = req.clone().id;

        let commands = custom_capabilities.to_vec();

        let result = serde_json::to_value(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                document_highlight_provider: Some(OneOf::Left(true)),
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

        log::info!(target: "aunic::lsp_server", "Sending initialize response");
        let _ = connection.sender.send(Message::Response(resp));
        log::info!(target: "aunic::lsp_server", "Initialize response sent successfully");

        let notification = Notification {
            method: "aunic/connected".to_string(),
            params: serde_json::json!({
                "message": "Aunic server connected",
                "timestamp": chrono::Utc::now().to_rfc3339()
            }),
        };
        let _ = connection.sender.send(Message::Notification(notification));
        log::info!(target: "aunic::lsp_server", "Sent aunic/connected notification");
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