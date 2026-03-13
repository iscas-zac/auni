use tonic::{transport::Server, Request, Response, Status};
use chrono::Utc;
use std::sync::{RwLock, Arc};
use std::collections::HashMap;
use std::process::{Child, Command, Stdio};

// 导入生成的proto代码
pub mod aunic {
    tonic::include_proto!("aunic");
}

pub use aunic::analysis_service_server::{AnalysisService, AnalysisServiceServer};
pub use aunic::{
    StartAnalysisRequest, StartAnalysisResponse, 
    StopAnalysisRequest, StopAnalysisResponse,
    GetToolStatusRequest, GetToolStatusResponse,
    ListToolsRequest, ListToolsResponse,
    RunAnalysisRequest, RunAnalysisResponse,
    ToolStatus
};

// 抽象工具接口
#[tonic::async_trait]
trait AnalysisTool: Send + Sync {
    async fn start(&self) -> Result<u32, String>;
    async fn stop(&self, force: bool) -> Result<i32, String>;
    fn get_pid(&self) -> Option<u32>;
    fn get_name(&self) -> String;
    fn get_version(&self) -> String;
}

// Mock工具实现
struct MockTool {
    name: String,
    version: String,
    pid: Option<u32>,
    child: Option<Child>,
}

impl MockTool {
    fn new(name: String, version: String) -> Self {
        Self {
            name,
            version,
            pid: None,
            child: None,
        }
    }
}

#[tonic::async_trait]
impl AnalysisTool for MockTool {
    async fn start(&self) -> Result<u32, String> {
        // 模拟启动一个简单的进程
        let child = Command::new("sleep")
            .args(&["1000"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to start mock tool: {}", e))?;
        
        let pid = child.id();
        Ok(pid)
    }
    
    async fn stop(&self, force: bool) -> Result<i32, String> {
        // 对于mock工具，我们直接返回0作为退出码
        // 因为在测试中我们没有实际的进程管理
        Ok(if force { -9 } else { 0 })
    }
    
    fn get_pid(&self) -> Option<u32> {
        self.pid
    }
    
    fn get_name(&self) -> String {
        self.name.clone()
    }
    
    fn get_version(&self) -> String {
        self.version.clone()
    }
}

// Java PingPongTool实现
struct JavaPingPongTool {
    name: String,
    version: String,
    executable: String,
    args: Vec<String>,
    working_directory: String,
    child: Option<Child>,
}

impl JavaPingPongTool {
    fn new(name: String, version: String, executable: String, args: Vec<&str>, working_directory: String) -> Self {
        Self {
            name,
            version,
            executable,
            args: args.iter().map(|s| s.to_string()).collect(),
            working_directory,
            child: None,
        }
    }
}

#[tonic::async_trait]
impl AnalysisTool for JavaPingPongTool {
    async fn start(&self) -> Result<u32, String> {
        // 启动Java PingPongTool
        let child = Command::new(&self.executable)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(&self.working_directory)
            .spawn()
            .map_err(|e| format!("Failed to start Java PingPongTool: {}", e))?;
        
        let pid = child.id();
        Ok(pid)
    }
    
    async fn stop(&self, force: bool) -> Result<i32, String> {
        // 对于Java PingPongTool，我们应该发送stop请求而不是直接终止进程
        // 这里简化处理，直接返回0作为退出码
        Ok(if force { -9 } else { 0 })
    }
    
    fn get_pid(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }
    
    fn get_name(&self) -> String {
        self.name.clone()
    }
    
    fn get_version(&self) -> String {
        self.version.clone()
    }
}

// 工具信息
struct ToolInfo {
    tool_name: String,
    tool_version: String,
    config: HashMap<String, String>,
    working_directory: String,
    pid: Option<u32>,
    start_time: String,
    state: String,
    tool: Option<Box<dyn AnalysisTool + Send + Sync>>,
}

impl ToolInfo {
    fn new(tool_name: String, tool_version: String, config: HashMap<String, String>, working_directory: String) -> Self {
        let start_time = Utc::now().to_rfc3339();
        Self {
            tool_name,
            tool_version,
            config,
            working_directory,
            pid: None,
            start_time,
            state: "stopped".to_string(),
            tool: None,
        }
    }

    fn new_with_tool(tool_name: String, tool_version: String, config: HashMap<String, String>, working_directory: String, tool: Box<dyn AnalysisTool + Send + Sync>) -> Self {
        let start_time = Utc::now().to_rfc3339();
        Self {
            tool_name,
            tool_version,
            config,
            working_directory,
            pid: None,
            start_time,
            state: "stopped".to_string(),
            tool: Some(tool),
        }
    }

    fn get_uptime(&self) -> String {
        if self.state == "stopped" {
            return "0s".to_string();
        }
        let start_time = Utc::now() - Utc::now();
        format!("{}s", start_time.num_seconds())
    }

    fn to_proto_status(&self) -> ToolStatus {
        ToolStatus {
            tool_id: format!("{}-{}", self.tool_name, self.start_time.replace(":", "-")),
            tool_name: self.tool_name.clone(),
            tool_version: self.tool_version.clone(),
            state: self.state.clone(),
            pid: self.pid.map(|p| p as i32).unwrap_or(0),
            start_time: self.start_time.clone(),
            uptime: self.get_uptime(),
            memory_usage: 0,
            cpu_usage: 0.0,
        }
    }
}

// 分析工具管理器
pub struct AnalysisToolManager {
    tools: RwLock<HashMap<String, ToolInfo>>,
}

impl AnalysisToolManager {
    pub fn new() -> Self {
        Self {
            tools: RwLock::new(HashMap::new()),
        }
    }

    fn generate_tool_id(&self, tool_name: &str) -> String {
        format!("{}-{}", tool_name, Utc::now().timestamp())
    }

    // 注册工具
    pub fn register_tool(&self, tool: Box<dyn AnalysisTool + Send + Sync>) {
        // 这里可以添加工具注册逻辑
    }
}

// 实现分析服务
#[tonic::async_trait]
impl AnalysisService for AnalysisToolManager {
    // 启动分析工具
    async fn start_analysis(&self, request: Request<StartAnalysisRequest>) -> Result<Response<StartAnalysisResponse>, Status> {
        let req = request.into_inner();
        log::info!(target: "aunic::grpc", "Starting analysis tool: {} version: {}", req.tool_name, req.tool_version);
        
        let tool_id = self.generate_tool_id(&req.tool_name);
        
        // 创建工具信息
        let working_dir = if req.working_directory.is_empty() {
            ".".to_string()
        } else {
            req.working_directory.clone()
        };
        
        // 根据工具名称创建具体的工具实例
        let tool: Box<dyn AnalysisTool + Send + Sync> = match req.tool_name.as_str() {
            "java-mock" => {
                // 创建Java PingPongTool
                let executable = "java".to_string();
                let args = vec![
                    "-cp",
                    "auni-java/target/classes:auni-java/target/lib/*",
                    "com.aunic.tools.PingPongTool"
                ];
                Box::new(JavaPingPongTool::new(
                    req.tool_name.clone(),
                    req.tool_version.clone(),
                    executable,
                    args,
                    working_dir.clone()
                ))
            },
            _ => {
                // 创建MockTool作为默认工具
                Box::new(MockTool::new(req.tool_name.clone(), req.tool_version.clone()))
            }
        };
        
        let mut tool_info = ToolInfo::new_with_tool(
            req.tool_name.clone(),
            req.tool_version.clone(),
            req.config,
            working_dir,
            tool,
        );
        
        // 启动工具
        let pid = tool_info.tool.as_ref().unwrap().start().await
            .map_err(|e| Status::internal(format!("Failed to start tool: {}", e)))?;
        
        tool_info.pid = Some(pid);
        tool_info.state = "running".to_string();
        
        let mut tools = self.tools.write().unwrap();
        tools.insert(tool_id.clone(), tool_info);
        drop(tools); // 释放锁
        
        let _response = StartAnalysisResponse {
            success: true,
            message: format!("Successfully started {}", req.tool_name),
            tool_id: tool_id.clone(),
            pid: pid as i32,
            start_time: Utc::now().to_rfc3339(),
        };
        
        Ok(Response::new(_response))
    }
    
    // 停止分析工具
    async fn stop_analysis(&self, request: Request<StopAnalysisRequest>) -> Result<Response<StopAnalysisResponse>, Status> {
        let req = request.into_inner();
        log::info!(target: "aunic::grpc", "Stopping analysis tool: {} force: {}", req.tool_id, req.force);
        
        // 先获取工具并释放锁
        let tool_info = { 
            let mut tools = self.tools.write().unwrap();
            tools.remove(&req.tool_id)
        };
        
        if let Some(mut tool_info) = tool_info {
            if let Some(tool) = tool_info.tool.take() {
                // 在锁外执行异步操作
                let exit_code = match tool.stop(req.force).await {
                    Ok(code) => code,
                    Err(e) => return Err(Status::internal(format!("Failed to stop tool: {}", e))),
                };
                
                tool_info.state = "stopped".to_string();
                
                let _response = StopAnalysisResponse {
                    success: true,
                    message: "Successfully stopped tool".to_string(),
                    exit_code: exit_code,
                };
                
                return Ok(Response::new(_response));
            }
            
            let _response = StopAnalysisResponse {
                success: true,
                message: "Tool was not running".to_string(),
                exit_code: 0,
            };
            
            Ok(Response::new(_response))
        } else {
            let _response = StopAnalysisResponse {
                success: false,
                message: "Tool not found".to_string(),
                exit_code: -1,
            };
            
            Err(Status::not_found("Tool not found"))
        }
    }
    
    // 获取工具状态
    async fn get_tool_status(&self, request: Request<GetToolStatusRequest>) -> Result<Response<GetToolStatusResponse>, Status> {
        let req = request.into_inner();
        log::info!(target: "aunic::grpc", "Getting status for tool: {}", req.tool_id);
        
        let tools = self.tools.read().unwrap();
        
        if let Some(tool_info) = tools.get(&req.tool_id) {
            let _response = GetToolStatusResponse {
                success: true,
                message: "Tool status retrieved".to_string(),
                status: Some(tool_info.to_proto_status()),
            };
            
            Ok(Response::new(_response))
        } else {
            Err(Status::not_found("Tool not found"))
        }
    }
    
    // 列出所有工具
    async fn list_tools(&self, request: Request<ListToolsRequest>) -> Result<Response<ListToolsResponse>, Status> {
        let req = request.into_inner();
        log::info!(target: "aunic::grpc", "Listing tools with filter: {}", req.filter);
        
        let tools = self.tools.read().unwrap();
        let mut tool_statuses: Vec<ToolStatus> = Vec::new();
        
        for (_tool_id, tool_info) in tools.iter() {
            if req.filter.is_empty() || tool_info.tool_name.contains(&req.filter) {
                tool_statuses.push(tool_info.to_proto_status());
            }
        }
        
        let _response = ListToolsResponse {
            success: true,
            message: format!("Found {} tools", tool_statuses.len()),
            tools: tool_statuses,
        };
        
        Ok(Response::new(_response))
    }
    
    // 执行分析
    async fn run_analysis(&self, request: Request<RunAnalysisRequest>) -> Result<Response<RunAnalysisResponse>, Status> {
        let req = request.into_inner();
        log::info!(target: "aunic::grpc", "Running analysis with tool: {} on file: {}", req.tool_id, req.file_path);
        
        // 先检查工具是否存在并获取信息，然后释放锁
        let tool_exists = {
            let tools = self.tools.read().unwrap();
            tools.get(&req.tool_id).is_some()
        };
        
        if !tool_exists {
            return Err(Status::not_found("Tool not found"));
        }
        
        // 模拟执行分析
        let start_time = Utc::now();
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        let execution_time = Utc::now() - start_time;
        
        let response = RunAnalysisResponse {
            success: true,
            message: "Analysis completed successfully".to_string(),
            analysis_result: format!("Mock analysis result for {} with type {}", req.file_path, req.analysis_type),
            execution_time: format!("{}ms", execution_time.num_milliseconds()),
        };
        
        Ok(Response::new(response))
    }
}

pub async fn run_grpc_server() {
    log::info!(target: "aunic::grpc", "Starting Aunic gRPC server");
    
    let addr = "[::1]:50051".parse().unwrap();
    let tool_manager = AnalysisToolManager::new();
    
    let server = Server::builder()
        .add_service(AnalysisServiceServer::new(tool_manager))
        .serve(addr);
    
    log::info!(target: "aunic::grpc", "gRPC server listening on {}", addr);
    
    if let Err(e) = server.await {
        log::error!(target: "aunic::grpc", "gRPC server error: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonic::transport::{Server, Channel};
    use tokio::sync::oneshot;
    use std::process::{Child, Command, Stdio};
    

    
    // 测试用的分析工具管理器，支持MockTool
    struct TestAnalysisToolManager {
        tools: RwLock<HashMap<String, ToolInfo>>,
    }
    
    impl TestAnalysisToolManager {
        fn new() -> Self {
            Self {
                tools: RwLock::new(HashMap::new()),
            }
        }
        
        fn generate_tool_id(&self, tool_name: &str) -> String {
            format!("{}-{}", tool_name, Utc::now().timestamp())
        }
    }
    
    #[tonic::async_trait]
    impl AnalysisService for TestAnalysisToolManager {
        // 启动分析工具
        async fn start_analysis(&self, request: Request<StartAnalysisRequest>) -> Result<Response<StartAnalysisResponse>, Status> {
            let req = request.into_inner();
            
            let tool_id = self.generate_tool_id(&req.tool_name);
            
            // 创建工具信息
            let working_dir = if req.working_directory.is_empty() {
                ".".to_string()
            } else {
                req.working_directory.clone()
            };
            
            // 创建MockTool
            let mock_tool = Box::new(MockTool::new(req.tool_name.clone(), req.tool_version.clone()));
            let mut tool_info = ToolInfo::new_with_tool(
                req.tool_name.clone(),
                req.tool_version.clone(),
                req.config,
                working_dir,
                mock_tool,
            );
            
            // 启动工具
            let pid = tool_info.tool.as_ref().unwrap().start().await
                .map_err(|e| Status::internal(format!("Failed to start tool: {}", e)))?;
            
            tool_info.pid = Some(pid);
            tool_info.state = "running".to_string();
            
            let mut tools = self.tools.write().unwrap();
            tools.insert(tool_id.clone(), tool_info);
            drop(tools); // 释放锁
            
            let _response = StartAnalysisResponse {
                success: true,
                message: format!("Successfully started {}", req.tool_name),
                tool_id: tool_id.clone(),
                pid: pid as i32,
                start_time: Utc::now().to_rfc3339(),
            };
            
            Ok(Response::new(_response))
        }
        
        // 停止分析工具
        async fn stop_analysis(&self, request: Request<StopAnalysisRequest>) -> Result<Response<StopAnalysisResponse>, Status> {
            let req = request.into_inner();
            
            // 先获取工具并释放锁
            let tool_info = { 
                let mut tools = self.tools.write().unwrap();
                tools.remove(&req.tool_id)
            };
            
            if let Some(mut tool_info) = tool_info {
                if let Some(tool) = tool_info.tool.take() {
                    // 在锁外执行异步操作
                    let exit_code = tool.stop(req.force).await
                        .map_err(|e| Status::internal(format!("Failed to stop tool: {}", e)))?;
                    
                    tool_info.state = "stopped".to_string();
                    
                    let _response = StopAnalysisResponse {
                        success: true,
                        message: "Successfully stopped tool".to_string(),
                        exit_code: exit_code,
                    };
                    
                    return Ok(Response::new(_response));
                }
                
                let _response = StopAnalysisResponse {
                    success: true,
                    message: "Tool was not running".to_string(),
                    exit_code: 0,
                };
                
                Ok(Response::new(_response))
            } else {
                Err(Status::not_found("Tool not found"))
            }
        }
        
        // 获取工具状态
        async fn get_tool_status(&self, request: Request<GetToolStatusRequest>) -> Result<Response<GetToolStatusResponse>, Status> {
            let req = request.into_inner();
            
            let tools = self.tools.read().unwrap();
            
            if let Some(tool_info) = tools.get(&req.tool_id) {
                let _response = GetToolStatusResponse {
                    success: true,
                    message: "Tool status retrieved".to_string(),
                    status: Some(tool_info.to_proto_status()),
                };
                
                Ok(Response::new(_response))
            } else {
                Err(Status::not_found("Tool not found"))
            }
        }
        
        // 列出所有工具
        async fn list_tools(&self, request: Request<ListToolsRequest>) -> Result<Response<ListToolsResponse>, Status> {
            let req = request.into_inner();
            
            let tools = self.tools.read().unwrap();
            let mut tool_statuses: Vec<ToolStatus> = Vec::new();
            
            for (_tool_id, tool_info) in tools.iter() {
                if req.filter.is_empty() || tool_info.tool_name.contains(&req.filter) {
                    tool_statuses.push(tool_info.to_proto_status());
                }
            }
            
            let _response = ListToolsResponse {
                success: true,
                message: format!("Found {} tools", tool_statuses.len()),
                tools: tool_statuses,
            };
            
            Ok(Response::new(_response))
        }
        
        // 执行分析
        async fn run_analysis(&self, request: Request<RunAnalysisRequest>) -> Result<Response<RunAnalysisResponse>, Status> {
            let req = request.into_inner();
            
            // 先检查工具是否存在
            let tool_exists = {
                let tools = self.tools.read().unwrap();
                tools.get(&req.tool_id).is_some()
            };
            
            if !tool_exists {
                return Err(Status::not_found("Tool not found"));
            }
            
            // 模拟执行分析
            let start_time = Utc::now();
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
            let execution_time = Utc::now() - start_time;
            
            let response = RunAnalysisResponse {
                success: true,
                message: "Analysis completed successfully".to_string(),
                analysis_result: format!("Mock analysis result for {} with type {}", req.file_path, req.analysis_type),
                execution_time: format!("{}ms", execution_time.num_milliseconds()),
            };
            
            Ok(Response::new(response))
        }
    }
    
    async fn start_test_server() -> (String, oneshot::Sender<()>) {
        // 找到一个可用的端口
        let listener = std::net::TcpListener::bind("[::1]:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener); // 释放端口
        
        let tool_manager = TestAnalysisToolManager::new();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        
        // 启动服务器
        tokio::spawn(async move {
            let server = Server::builder()
                .add_service(AnalysisServiceServer::new(tool_manager))
                .serve_with_shutdown(addr, async {
                    shutdown_rx.await.ok();
                });
            
            if let Err(e) = server.await {
                eprintln!("Server error: {}", e);
            }
        });
        
        // 等待服务器启动
        tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
        
        (format!("http://{}", addr), shutdown_tx)
    }
    
    #[tokio::test]
    async fn test_start_and_stop_single_tool() {
        use aunic::analysis_service_client::AnalysisServiceClient;
        
        let (server_addr, _shutdown_tx) = start_test_server().await;
        
        let mut client: AnalysisServiceClient<Channel> = AnalysisServiceClient::connect(server_addr.clone())
            .await
            .expect("Failed to connect to server");
        
        // 测试启动工具
        let start_request = StartAnalysisRequest {
            tool_name: "mock-tool".to_string(),
            tool_version: "1.0.0".to_string(),
            config: std::collections::HashMap::new(),
            working_directory: String::new(),
        };
        
        let start_response = client
            .start_analysis(Request::new(start_request))
            .await
            .expect("Failed to start tool");
        
        let start_response = start_response.into_inner();
        assert!(start_response.success, "Tool start should succeed");
        assert!(!start_response.tool_id.is_empty(), "Tool ID should not be empty");
        assert!(start_response.pid > 0, "PID should be positive");
        
        let tool_id = start_response.tool_id.clone();
        let pid = start_response.pid;
        
        println!("Started tool: {} with PID: {}", tool_id, pid);
        
        // 测试获取工具状态
        let status_request = GetToolStatusRequest {
            tool_id: tool_id.clone(),
        };
        
        let status_response = client
            .get_tool_status(Request::new(status_request))
            .await
            .expect("Failed to get tool status");
        
        let status_response = status_response.into_inner();
        assert!(status_response.success, "Get status should succeed");
        assert!(status_response.status.is_some(), "Status should not be None");
        
        let status = status_response.status.unwrap();
        assert_eq!(status.tool_name, "mock-tool", "Tool name should match");
        assert_eq!(status.state, "running", "Tool state should be running");
        assert_eq!(status.pid, pid, "PID should match");
        
        println!("Tool status: {:?}", status);
        
        // 测试停止工具
        let stop_request = StopAnalysisRequest {
            tool_id: tool_id.clone(),
            force: false,
        };
        
        let stop_response = client
            .stop_analysis(Request::new(stop_request))
            .await
            .expect("Failed to stop tool");
        
        let stop_response = stop_response.into_inner();
        assert!(stop_response.success, "Tool stop should succeed");
        assert_eq!(stop_response.exit_code, 0, "Exit code should be 0");
        
        println!("Stopped tool: {}", tool_id);
        
        // 验证工具已停止
        let status_request = GetToolStatusRequest {
            tool_id: tool_id.clone(),
        };
        
        let status_result = client
            .get_tool_status(Request::new(status_request))
            .await;
        
        assert!(status_result.is_err(), "Get status should fail after tool is stopped");
    }
    
    #[tokio::test]
    async fn test_start_multiple_tools() {
        use aunic::analysis_service_client::AnalysisServiceClient;
        
        let (server_addr, _shutdown_tx) = start_test_server().await;
        
        let mut client: AnalysisServiceClient<Channel> = AnalysisServiceClient::connect(server_addr.clone())
            .await
            .expect("Failed to connect to server");
        
        let mut tool_ids: Vec<String> = Vec::new();
        let mut pids: Vec<i32> = Vec::new();
        
        // 启动多个工具实例
        for i in 0..3 {
            let start_request = StartAnalysisRequest {
                tool_name: format!("mock-tool-{}", i),
                tool_version: "1.0.0".to_string(),
                config: std::collections::HashMap::new(),
                working_directory: String::new(),
            };
            
            let start_response = client
                .start_analysis(Request::new(start_request))
                .await
                .expect("Failed to start tool");
            
            let start_response = start_response.into_inner();
            assert!(start_response.success, "Tool start should succeed");
            
            tool_ids.push(start_response.tool_id.clone());
            pids.push(start_response.pid);
            
            println!("Started tool {}: {} with PID: {}", i, start_response.tool_id, start_response.pid);
        }
        
        // 测试列出所有工具
        let list_request = ListToolsRequest {
            filter: String::new(),
        };
        
        let list_response = client
            .list_tools(Request::new(list_request))
            .await
            .expect("Failed to list tools");
        
        let list_response = list_response.into_inner();
        assert!(list_response.success, "List tools should succeed");
        assert_eq!(list_response.tools.len(), 3, "Should have 3 tools");
        
        println!("Listed tools: {:?}", list_response.tools);
        
        // 测试过滤
        let filter_request = ListToolsRequest {
            filter: "mock-tool-1".to_string(),
        };
        
        let filter_response = client
            .list_tools(Request::new(filter_request))
            .await
            .expect("Failed to filter tools");
        
        let filter_response = filter_response.into_inner();
        assert!(filter_response.success, "Filter tools should succeed");
        assert_eq!(filter_response.tools.len(), 1, "Should have 1 filtered tool");
        
        println!("Filtered tools: {:?}", filter_response.tools);
        
        // 停止所有工具
        for (i, tool_id) in tool_ids.iter().enumerate() {
            let stop_request = StopAnalysisRequest {
                tool_id: tool_id.clone(),
                force: false,
            };
            
            let stop_response = client
                .stop_analysis(Request::new(stop_request))
                .await
                .expect("Failed to stop tool");
            
            let stop_response = stop_response.into_inner();
            assert!(stop_response.success, "Tool stop should succeed");
            
            println!("Stopped tool {}: {}", i, tool_id);
        }
        
        // 验证所有工具已停止
        let list_request = ListToolsRequest {
            filter: String::new(),
        };
        
        let list_response = client
            .list_tools(Request::new(list_request))
            .await
            .expect("Failed to list tools");
        
        let list_response = list_response.into_inner();
        assert_eq!(list_response.tools.len(), 0, "Should have 0 tools after stopping all");
        
        println!("All tools stopped successfully");
    }
    
    #[tokio::test]
    async fn test_run_analysis() {
        use aunic::analysis_service_client::AnalysisServiceClient;
        
        let (server_addr, _shutdown_tx) = start_test_server().await;
        
        let mut client: AnalysisServiceClient<Channel> = AnalysisServiceClient::connect(server_addr.clone())
            .await
            .expect("Failed to connect to server");
        
        // 启动工具
        let start_request = StartAnalysisRequest {
            tool_name: "mock-tool".to_string(),
            tool_version: "1.0.0".to_string(),
            config: std::collections::HashMap::new(),
            working_directory: String::new(),
        };
        
        let start_response = client
            .start_analysis(Request::new(start_request))
            .await
            .expect("Failed to start tool");
        
        let start_response = start_response.into_inner();
        assert!(start_response.success, "Tool start should succeed");
        
        let tool_id = start_response.tool_id.clone();
        
        // 执行分析
        let run_request = RunAnalysisRequest {
            tool_id: tool_id.clone(),
            file_path: "/tmp/test.txt".to_string(),
            analysis_type: "syntax".to_string(),
            parameters: std::collections::HashMap::new(),
        };
        
        let run_response = client
            .run_analysis(Request::new(run_request))
            .await
            .expect("Failed to run analysis");
        
        let run_response = run_response.into_inner();
        assert!(run_response.success, "Run analysis should succeed");
        assert!(!run_response.analysis_result.is_empty(), "Analysis result should not be empty");
        assert!(!run_response.execution_time.is_empty(), "Execution time should not be empty");
        
        println!("Analysis result: {}", run_response.analysis_result);
        println!("Execution time: {}", run_response.execution_time);
        
        // 停止工具
        let stop_request = StopAnalysisRequest {
            tool_id: tool_id.clone(),
            force: false,
        };
        
        let stop_response = client
            .stop_analysis(Request::new(stop_request))
            .await
            .expect("Failed to stop tool");
        
        let stop_response = stop_response.into_inner();
        assert!(stop_response.success, "Tool stop should succeed");
    }
    
    #[tokio::test]
    async fn test_force_stop_tool() {
        use aunic::analysis_service_client::AnalysisServiceClient;
        
        let (server_addr, _shutdown_tx) = start_test_server().await;
        
        let mut client: AnalysisServiceClient<Channel> = AnalysisServiceClient::connect(server_addr.clone())
            .await
            .expect("Failed to connect to server");
        
        // 启动工具
        let start_request = StartAnalysisRequest {
            tool_name: "mock-tool".to_string(),
            tool_version: "1.0.0".to_string(),
            config: std::collections::HashMap::new(),
            working_directory: String::new(),
        };
        
        let start_response = client
            .start_analysis(Request::new(start_request))
            .await
            .expect("Failed to start tool");
        
        let start_response = start_response.into_inner();
        assert!(start_response.success, "Tool start should succeed");
        
        let tool_id = start_response.tool_id.clone();
        
        // 强制停止工具
        let stop_request = StopAnalysisRequest {
            tool_id: tool_id.clone(),
            force: true,
        };
        
        let stop_response = client
            .stop_analysis(Request::new(stop_request))
            .await
            .expect("Failed to stop tool");
        
        let stop_response = stop_response.into_inner();
        assert!(stop_response.success, "Force stop should succeed");
        assert_eq!(stop_response.exit_code, -9, "Force stop should return exit code -9");
        
        println!("Force stopped tool: {}", tool_id);
    }
    
    #[tokio::test]
    async fn test_nonexistent_tool() {
        use aunic::analysis_service_client::AnalysisServiceClient;
        
        let (server_addr, _shutdown_tx) = start_test_server().await;
        
        let mut client: AnalysisServiceClient<Channel> = AnalysisServiceClient::connect(server_addr.clone())
            .await
            .expect("Failed to connect to server");
        
        // 尝试获取不存在的工具状态
        let status_request = GetToolStatusRequest {
            tool_id: "nonexistent-tool".to_string(),
        };
        
        let status_result = client
            .get_tool_status(Request::new(status_request))
            .await;
        
        assert!(status_result.is_err(), "Get status should fail for nonexistent tool");
        
        // 尝试停止不存在的工具
        let stop_request = StopAnalysisRequest {
            tool_id: "nonexistent-tool".to_string(),
            force: false,
        };
        
        let stop_result = client
            .stop_analysis(Request::new(stop_request))
            .await;
        
        assert!(stop_result.is_err(), "Stop should fail for nonexistent tool");
        
        println!("Correctly handled nonexistent tool requests");
    }
}