mod logger;
mod lsp_server;
mod grpc_server;

use logger::{init_logger, AunicLogger};
use std::thread;
use tokio::runtime::Runtime;

fn main() {
    // 初始化日志系统
    init_logger();
    let _logger = AunicLogger::new();
    
    log::info!(target: "aunic::server", "Aunic Server starting...");
    
    // 启动gRPC服务器线程
    let _grpc_thread = thread::spawn(|| {
        let rt = Runtime::new().unwrap();
        rt.block_on(grpc_server::run_grpc_server());
    });
    
    // 运行LSP服务器（使用stdio）
    lsp_server::run_stdio_server();
    
    // 当LSP服务器退出时，等待gRPC服务器线程结束
    // 这里应该添加关闭其他分析工具的逻辑
    log::info!(target: "aunic::server", "Shutting down gRPC server");
    // 注意：实际实现中需要优雅地关闭gRPC服务器
    // 这里暂时不做处理，因为gRPC服务器逻辑还未实现
}
