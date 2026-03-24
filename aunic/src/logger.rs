use chrono::Local;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

pub struct AunicLogger {
    port: Mutex<Option<u16>>,
    log_file: Mutex<Option<std::fs::File>>,
}

impl AunicLogger {
    pub fn new() -> Self {
        let log_file = Self::create_log_file();
        
        AunicLogger {
            port: Mutex::new(None),
            log_file: Mutex::new(log_file),
        }
    }

    fn create_log_file() -> Option<std::fs::File> {
        // 确保日志目录存在
        let log_dir = Path::new("./logs");
        if !log_dir.exists() {
            if let Err(_e) = std::fs::create_dir_all(log_dir) {
                // 这里不能使用log!宏，因为日志系统还未初始化
                // 只能在日志文件创建失败时使用标准错误
                // 但为了保持LSP协议的纯净，我们暂时忽略这些错误
                return None;
            }
        }
        
        // 创建或追加到日志文件
        let log_path = log_dir.join(format!("aunic_{}.log", Local::now().format("%Y%m%d_%H%M%S")));
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
        {
            Ok(file) => Some(file),
            Err(_) => {
                // 这里不能使用log!宏，因为日志系统还未初始化
                // 只能在日志文件创建失败时使用标准错误
                // 但为了保持LSP协议的纯净，我们暂时忽略这些错误
                return None;
            }
        }
    }

    pub fn set_port(&self, port: u16) {
        if let Ok(mut p) = self.port.lock() {
            *p = Some(port);
        }
    }

    pub fn get_port(&self) -> Option<u16> {
        self.port.lock().ok().and_then(|p| *p)
    }

    fn format_log(&self, record: &Record) -> String {
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let level = record.level();
        let target = record.target();
        let args = record.args();
        
        let port_info = self.get_port()
            .map(|p| format!(" [Port:{}]", p))
            .unwrap_or_default();
        
        format!("[{}] [{}]{} [{}] {}\n", timestamp, level, port_info, target, args)
    }
}

impl Log for AunicLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Trace
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let log_message = self.format_log(record);
            
            // 输出到控制台
            print!("{}", log_message);
            
            // 写入日志文件
            if let Ok(mut file) = self.log_file.lock() {
                if let Some(f) = file.as_mut() {
                    let _ = f.write_all(log_message.as_bytes());
                    let _ = f.flush();
                }
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.log_file.lock() {
            if let Some(f) = file.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

impl Default for AunicLogger {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AunicLogger {
    fn drop(&mut self) {
        // 确保日志文件被刷新和关闭
        self.flush();
    }
}

pub fn init_logger() -> &'static AunicLogger {
    static LOGGER: std::sync::OnceLock<AunicLogger> = std::sync::OnceLock::new();
    
    let logger = LOGGER.get_or_init(|| AunicLogger::new());
    
    // 设置日志级别为Trace（最低等级，记录所有信息）
    log::set_logger(logger)
        .map(|()| log::set_max_level(LevelFilter::Trace))
        .expect("Failed to initialize logger");
    
    logger
}

#[macro_export]
macro_rules! log_event {
    (info, $target:expr, $($arg:tt)*) => {
        log::info!(target: $target, $($arg)*)
    };
    (debug, $target:expr, $($arg:tt)*) => {
        log::debug!(target: $target, $($arg)*)
    };
    (warn, $target:expr, $($arg:tt)*) => {
        log::warn!(target: $target, $($arg)*)
    };
    (error, $target:expr, $($arg:tt)*) => {
        log::error!(target: $target, $($arg)*)
    };
}

#[macro_export]
macro_rules! log_tool_start {
    ($tool_name:expr) => {
        log::info!(target: "aunic::tool", "Starting tool: {}", $tool_name);
    };
}

#[macro_export]
macro_rules! log_tool_stop {
    ($tool_name:expr) => {
        log::info!(target: "aunic::tool", "Stopping tool: {}", $tool_name);
    };
}

#[macro_export]
macro_rules! log_tool_ready {
    ($tool_name:expr, $pid:expr) => {
        log::info!(target: "aunic::tool", "Tool {} ready with PID: {}", $tool_name, $pid);
    };
}

#[macro_export]
macro_rules! log_request {
    ($tool_name:expr, $request:expr) => {
        log::debug!(target: "aunic::tool", "Sending request to {}: {}", $tool_name, $request);
    };
}

#[macro_export]
macro_rules! log_response {
    ($tool_name:expr, $response:expr) => {
        log::debug!(target: "aunic::tool", "Received response from {}: {}", $tool_name, $response);
    };
}
