use chrono::Local;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct AunicLogger {
    port: Mutex<Option<u16>>,
    log_file: Mutex<Option<std::fs::File>>,
    print_to_stdout: bool,
}

impl AunicLogger {
    pub fn new(print_to_stdout: bool, log_path: Option<PathBuf>) -> Self {
        let log_file = Self::create_log_file(log_path);
        
        AunicLogger {
            port: Mutex::new(None),
            log_file: Mutex::new(log_file),
            print_to_stdout,
        }
    }

    fn create_log_file(log_path: Option<PathBuf>) -> Option<std::fs::File> {
        let log_path = match log_path {
            Some(path) => path,
            None => {
                let log_dir = Path::new("./logs");
                if !log_dir.exists() {
                    if let Err(_e) = std::fs::create_dir_all(log_dir) {
                        return None;
                    }
                }
                log_dir.join(format!("aunic_{}.log", Local::now().format("%Y%m%d_%H%M%S")))
            }
        };
        
        if let Some(parent) = log_path.parent() {
            if !parent.exists() {
                if let Err(_e) = std::fs::create_dir_all(parent) {
                    return None;
                }
            }
        }
        
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            Ok(file) => {
                // eprintln!("[LOGGER] Log file created at: {}", log_path.display());
                Some(file)
            }
            Err(e) => {
                // eprintln!("[LOGGER] Failed to create log file at {}: {}", log_path.display(), e);
                None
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

    pub fn write_log(&self, level: Level, target: &str, message: &str) {
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let port_info = self.get_port()
            .map(|p| format!(" [Port:{}]", p))
            .unwrap_or_default();
        let log_message = format!("[{}] [{}]{} [{}] {}\n", timestamp, level, port_info, target, message);
        
        if self.print_to_stdout {
            print!("{}", log_message);
        }
        
        if let Ok(mut file) = self.log_file.lock() {
            if let Some(f) = file.as_mut() {
                let _ = f.write_all(log_message.as_bytes());
                let _ = f.flush();
            }
        }
    }
}

impl Log for AunicLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Trace
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let log_message = self.format_log(record);
            
            if self.print_to_stdout {
                print!("{}", log_message);
            }
            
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
        Self::new(true, None)
    }
}

impl Drop for AunicLogger {
    fn drop(&mut self) {
        self.flush();
    }
}

pub fn init_logger(print_to_stdout: bool, log_path: Option<PathBuf>) -> &'static AunicLogger {
    static LOGGER: std::sync::OnceLock<AunicLogger> = std::sync::OnceLock::new();
    
    let logger = LOGGER.get_or_init(|| AunicLogger::new(print_to_stdout, log_path));
    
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

#[macro_export]
macro_rules! log_task {
    ($state:expr, $trace_id:expr, $($arg:tt)*) => {
        log::info!(target: &format!("aunic::task::{}", $state), "[TASK:{}] {}", $trace_id, format!($($arg)*))
    };
}
