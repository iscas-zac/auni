use lsp_server::{Connection, Message, Response, Notification};
use lsp_types::*;
use dashmap::DashMap;
use std::sync::Arc;
use std::collections::HashMap;
use crossbeam_channel::Sender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;
use std::sync::Weak;

use crate::comm_monitor::CommMonitor;

pub struct ActionContext {
    pub documents: Arc<DashMap<String, String>>,
}

pub type ActionHandler = Box<dyn Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send>;

pub type DocumentHighlightHandler = Box<dyn Fn(&str, Position, &DashMap<String, String>) -> Option<Vec<DocumentHighlight>> + Send + 'static>;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ToolType {
    External,
    Builtin,
    Inline,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InteractionDescriptor {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub version: String,
    pub status: String,
    pub tool_type: ToolType,
    #[serde(default)]
    pub interactions: Vec<InteractionDescriptor>,
}

impl ToolDescriptor {
    pub fn new(name: &str, version: &str, tool_type: ToolType) -> Self {
        Self {
            name: name.to_string(),
            version: version.to_string(),
            status: "Online".to_string(),
            tool_type,
            interactions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TaskInfo {
    pub trace_id: String,
    pub worker_id: String,
    pub interaction: String,
    pub start_time: u64,
}

struct ToolRegistry {
    tools: Vec<ToolDescriptor>,
}

impl ToolRegistry {
    fn new() -> Self {
        Self { tools: Vec::new() }
    }

    fn register(&mut self, tool: ToolDescriptor) {
        if let Some(existing) = self.tools.iter_mut().find(|t| t.name == tool.name) {
            for interaction in tool.interactions {
                if !existing.interactions.iter().any(|i| i.name == interaction.name) {
                    existing.interactions.push(interaction);
                }
            }
        } else {
            self.tools.push(tool);
        }
    }

    fn add_interaction(&mut self, tool_name: &str, interaction: InteractionDescriptor) {
        if let Some(tool) = self.tools.iter_mut().find(|t| t.name == tool_name) {
            if !tool.interactions.iter().any(|i| i.name == interaction.name) {
                tool.interactions.push(interaction);
            }
        }
    }

    fn list_workers(&self) -> Vec<ToolDescriptor> {
        self.tools.clone()
    }
}

struct TaskTracker {
    tasks: DashMap<String, TaskInfo>,
}

impl TaskTracker {
    fn new() -> Self {
        Self { tasks: DashMap::new() }
    }

    fn start_task(&self, trace_id: String, worker_id: String, interaction: String) -> TaskInfo {
        let info = TaskInfo {
            trace_id: trace_id.clone(),
            worker_id,
            interaction,
            start_time: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
        };
        self.tasks.insert(trace_id, info.clone());
        info
    }

    fn complete_task(&self, trace_id: &str) -> Option<TaskInfo> {
        self.tasks.remove(trace_id).map(|(k, v)| v)
    }

    fn list_active_tasks(&self) -> Vec<TaskInfo> {
        self.tasks.iter().map(|r| r.value().clone()).collect()
    }
}

pub struct NotificationSender {
    sender: Sender<Message>,
    monitor: Weak<CommMonitor>,
}

impl NotificationSender {
    pub fn new(sender: Sender<Message>, monitor: Weak<CommMonitor>) -> Self {
        Self { sender, monitor }
    }

    pub fn send(&self, msg: Message) -> Result<(), ()> {
        if let Some(monitor) = self.monitor.upgrade() {
            match &msg {
                Message::Notification(notif) => {
                    monitor.log_lsp_server_notification(&notif.method, &notif.params);
                }
                Message::Response(resp) => {
                    let method = "response".to_string();
                    let result = resp.result.as_ref().unwrap_or(&serde_json::Value::Null);
                    monitor.log_lsp_response(&method, result);
                }
                _ => {}
            }
        }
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
        
        self.send(Message::Notification(notification))
    }
}

pub type OnStartHandler = Box<dyn Fn(NotificationSender) + Send + 'static>;

pub struct LspServer {
    documents: Arc<DashMap<String, String>>,
    actions: HashMap<String, ActionHandler>,
    custom_capabilities: Vec<String>,
    document_highlight_handler: Option<DocumentHighlightHandler>,
    on_start_handler: Option<OnStartHandler>,
    tool_registry: Arc<Mutex<ToolRegistry>>,
    task_tracker: Arc<TaskTracker>,
    action_to_tool: HashMap<String, String>,
    current_tool: Option<String>,
    monitor: Option<Arc<CommMonitor>>,
}

impl LspServer {
    pub fn new() -> Self {
        Self {
            documents: Arc::new(DashMap::new()),
            actions: HashMap::new(),
            custom_capabilities: Vec::new(),
            document_highlight_handler: None,
            on_start_handler: None,
            tool_registry: Arc::new(Mutex::new(ToolRegistry::new())),
            task_tracker: Arc::new(TaskTracker::new()),
            action_to_tool: HashMap::new(),
            current_tool: None,
            monitor: None,
        }
    }

    pub fn with_monitor(mut self, monitor: Arc<CommMonitor>) -> Self {
        self.monitor = Some(monitor);
        self
    }

    pub fn register_tool(mut self, tool: ToolDescriptor) -> Self {
        let tool_name = tool.name.clone();
        {
            let mut registry = self.tool_registry.lock().unwrap();
            registry.register(tool);
        }
        self.current_tool = Some(tool_name);
        self
    }

    pub fn register_builtin_treesitter(self) -> Self {
        {
            let mut registry = self.tool_registry.lock().unwrap();
            registry.register(ToolDescriptor::new("treesitter", env!("CARGO_PKG_VERSION"), ToolType::Builtin));
        }
        self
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

    pub fn on_action<F>(self, action_name: &str, handler: F) -> Self
    where
        F: Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send + 'static,
    {
        self.on_action_inner(action_name, "", handler)
    }

    pub fn on_action_with_desc<F>(self, action_name: &str, description: &str, handler: F) -> Self
    where
        F: Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send + 'static,
    {
        self.on_action_inner(action_name, description, handler)
    }

    fn on_action_inner<F>(mut self, action_name: &str, description: &str, handler: F) -> Self
    where
        F: Fn(serde_json::Value, &ActionContext) -> Option<serde_json::Value> + Send + 'static,
    {
        let full_name = format!("aunic/{}", action_name);
        if !self.custom_capabilities.contains(&full_name) {
            self.custom_capabilities.push(full_name.clone());
        }
        self.actions.insert(full_name.clone(), Box::new(handler));

        if let Some(ref tool_name) = self.current_tool {
            self.action_to_tool.insert(full_name.clone(), tool_name.clone());
            let mut registry = self.tool_registry.lock().unwrap();
            registry.add_interaction(tool_name, InteractionDescriptor {
                name: action_name.to_string(),
                description: description.to_string(),
            });
        }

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
        let mut actions = self.actions;
        let mut custom_capabilities = self.custom_capabilities;
        let tool_registry = self.tool_registry;
        let task_tracker = self.task_tracker;
        let handler = make_handler();
        let monitor = self.monitor;

        Self::ensure_builtin_actions(&mut actions, &mut custom_capabilities, &tool_registry, &task_tracker);

        let monitor_weak = monitor.as_ref().map(Arc::downgrade).unwrap_or_default();
        let sender = Arc::new(NotificationSender { 
            sender: connection.sender.clone(), 
            monitor: monitor_weak.clone() 
        });
        
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let shutdown_flag_clone = shutdown_flag.clone();

        log::info!(target: "aunic::lsp_server", "Starting outbound thread...");
        let monitor_weak_clone = monitor_weak.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let mut broadcast_rx = outbound_rx;
                let sender_clone = sender.clone();
                let monitor_for_loop = monitor_weak;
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
                                    handler(&NotificationSender { sender: sender_clone.sender.clone(), monitor: monitor_for_loop.clone() }, value);
                                }
                                Err(_) => break,
                            }
                        }
                        _ = tokio::time::sleep(tokio::time::Duration::from_millis(100)) => {
                        }
                    }
                }
            });
        });

        for msg in &connection.receiver {
            if let Some(ref m) = monitor {
                match &msg {
                    Message::Request(req) => {
                        m.log_lsp_request(&req.method, &req.params);
                    }
                    Message::Notification(notif) => {
                        m.log_lsp_notification(&notif.method, &notif.params);
                    }
                    Message::Response(resp) => {
                        m.log_lsp_response("response", resp.result.as_ref().unwrap_or(&serde_json::Value::Null));
                    }
                }
            }

            match msg {
                Message::Request(req) => {
                    log::debug!(target: "aunic::lsp_server", "Received request: {}", req.method);

                    match req.method.as_str() {
                        "initialize" => {
                            Self::handle_initialize(&connection, &req, &custom_capabilities, &monitor_weak_clone);
                        }
                        "shutdown" => {
                            Self::handle_shutdown(&connection, &req, &monitor_weak_clone);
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
        let mut actions = self.actions;
        let mut custom_capabilities = self.custom_capabilities;
        let document_highlight_handler = self.document_highlight_handler;
        let on_start_handler = self.on_start_handler;
        let tool_registry = self.tool_registry;
        let task_tracker = self.task_tracker;
        let action_to_tool = self.action_to_tool;
        let monitor = self.monitor;

        log::info!(target: "aunic::lsp_server", "CommMonitor initialized: {}", monitor.is_some());

        Self::ensure_builtin_actions(&mut actions, &mut custom_capabilities, &tool_registry, &task_tracker);

        let monitor_weak = monitor.as_ref().map(Arc::downgrade).unwrap_or_default();
        if let Some(handler) = on_start_handler {
            let sender = NotificationSender { 
                sender: connection.sender.clone(), 
                monitor: monitor_weak.clone() 
            };
            handler(sender);
        }

        log::info!(target: "aunic::lsp_server", "Entering message loop");
        let mut msg_count = 0;
        for msg in &connection.receiver {
            msg_count += 1;
            log::info!(target: "aunic::lsp_server", "Received message #{}: {:?}", msg_count, msg);
            
            if let Some(ref m) = monitor {
                log::info!(target: "aunic::lsp_server", "Logging message to CommMonitor");
                match &msg {
                    Message::Request(req) => {
                        log::info!(target: "aunic::lsp_server", "Logging request: {}", req.method);
                        m.log_lsp_request(&req.method, &req.params);
                    }
                    Message::Notification(notif) => {
                        log::info!(target: "aunic::lsp_server", "Logging notification: {}", notif.method);
                        m.log_lsp_notification(&notif.method, &notif.params);
                    }
                    Message::Response(resp) => {
                        log::info!(target: "aunic::lsp_server", "Logging response: {:?}", resp.id);
                        m.log_lsp_response("response", resp.result.as_ref().unwrap_or(&serde_json::Value::Null));
                    }
                }
            }

            match msg {
                Message::Request(req) => {
                    log::debug!(target: "aunic::lsp_server", "Received request: {}", req.method);

                    match req.method.as_str() {
                        "initialize" => {
                            Self::handle_initialize(&connection, &req, &custom_capabilities, &monitor_weak);
                        }
                        "shutdown" => {
                            Self::handle_shutdown(&connection, &req, &monitor_weak);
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
                                        Self::send_message_with_log(&connection.sender, Message::Response(resp), &monitor_weak);
                                    } else {
                                        let resp = Response {
                                            id: req.id.clone(),
                                            result: Some(serde_json::Value::Null),
                                            error: None,
                                        };
                                        Self::send_message_with_log(&connection.sender, Message::Response(resp), &monitor_weak);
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

                                    let trace_id = format!("task-{}", uuid::Uuid::new_v4());
                                    let worker_id = action_to_tool.get(name).cloned().unwrap_or_else(|| name.to_string());
                                    let interaction = name.strip_prefix("aunic/").unwrap_or(name).to_string();

                                    let task_info = task_tracker.start_task(trace_id.clone(), worker_id.clone(), interaction.clone());
                                    let _ = Self::send_task_notification(&connection.sender, "TaskStarted", &task_info, &monitor_weak);

                                    let result = handler(params, &ctx);
                                    log::info!(target: "aunic::lsp_server", "Handler result: {:?}", result);

                                    task_tracker.complete_task(&trace_id);
                                    let _ = Self::send_task_completed_notification(&connection.sender, &trace_id, &worker_id, result.is_some(), &monitor_weak);
                                    
                                    let resp = Response {
                                        id: req.id.clone(),
                                        result: result.or(Some(serde_json::Value::Null)),
                                        error: None,
                                    };
                                    Self::send_message_with_log(&connection.sender, Message::Response(resp), &monitor_weak);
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

    fn ensure_builtin_actions(
        actions: &mut HashMap<String, ActionHandler>,
        custom_capabilities: &mut Vec<String>,
        tool_registry: &Arc<Mutex<ToolRegistry>>,
        task_tracker: &Arc<TaskTracker>,
    ) {
        let list_workers_name = "aunic/listWorkers".to_string();
        if !custom_capabilities.contains(&list_workers_name) {
            custom_capabilities.push(list_workers_name.clone());
        }
        if !actions.contains_key(&list_workers_name) {
            let registry = tool_registry.clone();
            actions.insert(list_workers_name, Box::new(move |_params, _ctx| {
                let reg = registry.lock().unwrap();
                let workers = reg.list_workers();
                Some(serde_json::json!({ "workers": workers }))
            }));
        }

        let list_tasks_name = "aunic/listTasks".to_string();
        if !custom_capabilities.contains(&list_tasks_name) {
            custom_capabilities.push(list_tasks_name.clone());
        }
        if !actions.contains_key(&list_tasks_name) {
            let tracker = task_tracker.clone();
            actions.insert(list_tasks_name, Box::new(move |_params, _ctx| {
                let tasks = tracker.list_active_tasks();
                Some(serde_json::json!({ "tasks": tasks }))
            }));
        }
    }

    fn send_message_with_log(sender: &Sender<Message>, msg: Message, monitor: &Weak<CommMonitor>) {
        if let Some(monitor) = monitor.upgrade() {
            match &msg {
                Message::Notification(notif) => {
                    monitor.log_lsp_server_notification(&notif.method, &notif.params);
                }
                Message::Response(resp) => {
                    let method = "response".to_string();
                    let result = resp.result.as_ref().unwrap_or(&serde_json::Value::Null);
                    monitor.log_lsp_response(&method, result);
                }
                _ => {}
            }
        }
        let _ = sender.send(msg);
    }

    fn handle_initialize(connection: &Connection, req: &lsp_server::Request, custom_capabilities: &[String], monitor: &Weak<CommMonitor>) {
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
        Self::send_message_with_log(&connection.sender, Message::Response(resp), monitor);
        log::info!(target: "aunic::lsp_server", "Initialize response sent successfully");

        let notification = Notification {
            method: "aunic/connected".to_string(),
            params: serde_json::json!({
                "message": "Aunic server connected",
                "timestamp": chrono::Utc::now().to_rfc3339()
            }),
        };
        Self::send_message_with_log(&connection.sender, Message::Notification(notification), monitor);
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

    fn send_task_notification(sender: &Sender<Message>, event_type: &str, task_info: &TaskInfo, monitor: &Weak<CommMonitor>) -> Result<(), ()> {
        let params = serde_json::json!({
            event_type: {
                "trace_id": task_info.trace_id,
                "worker_id": task_info.worker_id,
                "interaction": task_info.interaction,
            }
        });
        let notification = Notification {
            method: "aunic/workerStatusChanged".to_string(),
            params,
        };
        if let Some(m) = monitor.upgrade() {
            m.log_lsp_server_notification(&notification.method, &notification.params);
        }
        sender.send(Message::Notification(notification)).map_err(|_| ())
    }

    fn send_task_completed_notification(sender: &Sender<Message>, trace_id: &str, worker_id: &str, success: bool, monitor: &Weak<CommMonitor>) -> Result<(), ()> {
        let event_type = if success { "TaskCompleted" } else { "TaskFailed" };
        let params = if success {
            serde_json::json!({
                event_type: {
                    "trace_id": trace_id,
                    "worker_id": worker_id,
                }
            })
        } else {
            serde_json::json!({
                event_type: {
                    "trace_id": trace_id,
                    "worker_id": worker_id,
                    "error": "handler returned null",
                }
            })
        };
        let notification = Notification {
            method: "aunic/workerStatusChanged".to_string(),
            params,
        };
        if let Some(m) = monitor.upgrade() {
            m.log_lsp_server_notification(&notification.method, &notification.params);
        }
        sender.send(Message::Notification(notification)).map_err(|_| ())
    }

    fn handle_shutdown(connection: &Connection, req: &lsp_server::Request, monitor: &Weak<CommMonitor>) {
        let id = req.id.clone();
        let resp = Response {
            id,
            result: Some(serde_json::Value::Null),
            error: None,
        };
        Self::send_message_with_log(&connection.sender, Message::Response(resp), monitor);
    }
}

impl Default for LspServer {
    fn default() -> Self {
        Self::new()
    }
}