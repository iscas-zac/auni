use std::io::{Write, BufRead};

#[tokio::test]
async fn test_pingpong_tool() {
    // 硬编码pingpongtool的路径和打开方式
    println!("Starting Java tool directly...");
    let mut child = std::process::Command::new("java")
        .args([
            "-cp", 
            "../auni-java/target/aunic-java-0.1.0.jar:../auni-java/target/lib/*", 
            "com.aunic.client.PingPongClient"
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .current_dir(".")
        .spawn()
        .expect("Failed to start Java tool");
    
    println!("Java tool started with PID: {}", child.id());
    
    // 获取标准输入和输出
    let mut stdin = child.stdin.take().expect("Failed to get stdin");
    let stdout = child.stdout.take().expect("Failed to get stdout");
    let mut reader = std::io::BufReader::new(stdout);
    
    // 读取工具的启动输出
    let mut buffer = String::new();
    loop {
        match reader.read_line(&mut buffer) {
            Ok(n) if n > 0 => {
                let line = buffer.trim().to_string();
                println!("Tool output: {}", line);
                if line.contains("PingPongClient started, waiting for input...") {
                    break;
                }
                buffer.clear();
            },
            Ok(_) => break,
            Err(e) => {
                println!("Error reading output: {}", e);
                break;
            }
        }
    }
    
    // 发送ping消息
    println!("Sending ping message...");
    writeln!(stdin, "ping").expect("Failed to write to stdin");
    stdin.flush().expect("Failed to flush stdin");
    println!("Ping message sent");
    
    // 读取响应
    println!("Waiting for response...");
    let mut response = String::new();
    let mut found_pong = false;
    for _ in 0..5 {
        match reader.read_line(&mut response) {
            Ok(n) if n > 0 => {
                let line = response.trim().to_string();
                println!("Tool response: {}", line);
                if line.contains("[AUNIC] pong") {
                    println!("Successfully received pong response with identifier");
                    found_pong = true;
                    break;
                }
                response.clear();
            },
            Ok(_) => {
                println!("No more input");
                break;
            },
            Err(e) => {
                println!("Error reading response: {}", e);
                break;
            }
        }
    }
    
    // 验证是否收到了带有标识符的pong响应
    assert!(found_pong, "Should receive pong response with identifier");
    
    // 发送exit消息
    println!("Sending exit message...");
    writeln!(stdin, "exit").expect("Failed to write to stdin");
    stdin.flush().expect("Failed to flush stdin");
    
    // 等待工具退出
    println!("Waiting for tool to exit...");
    match child.wait() {
        Ok(status) => {
            println!("Tool exited with status: {}", status);
            // 第一个断言：验证工具成功启动和退出
            assert!(status.success(), "Tool should exit successfully");
        },
        Err(e) => {
            println!("Error waiting for tool: {}", e);
            panic!("Failed to wait for tool: {}", e);
        }
    }
    
    println!("Test completed");
}

#[tokio::test]
async fn test_tool_direct_communication() {
    // 直接测试与Java工具的通信
    println!("Testing direct tool communication...");
    
    // 启动Java工具
    let mut child = std::process::Command::new("java")
        .args([
            "-cp", 
            "../auni-java/target/aunic-java-0.1.0.jar:../auni-java/target/lib/*", 
            "com.aunic.client.PingPongClient"
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .current_dir(".")
        .spawn()
        .expect("Failed to start Java tool");
    
    println!("Java tool started with PID: {}", child.id());
    
    // 获取标准输入和输出
    let mut stdin = child.stdin.take().expect("Failed to get stdin");
    let stdout = child.stdout.take().expect("Failed to get stdout");
    let mut reader = std::io::BufReader::new(stdout);
    
    // 读取工具的启动输出
    let mut buffer = String::new();
    loop {
        match reader.read_line(&mut buffer) {
            Ok(n) if n > 0 => {
                let line = buffer.trim().to_string();
                println!("Tool output: {}", line);
                if line.contains("PingPongClient started, waiting for input...") {
                    break;
                }
                buffer.clear();
            },
            Ok(_) => break,
            Err(e) => {
                println!("Error reading output: {}", e);
                break;
            }
        }
    }
    
    // 发送ping消息
    println!("Sending ping message...");
    writeln!(stdin, "ping").expect("Failed to write to stdin");
    stdin.flush().expect("Failed to flush stdin");
    println!("Ping message sent");
    
    // 读取响应
    println!("Waiting for response...");
    let mut response = String::new();
    let mut found_pong = false;
    for _ in 0..5 {
        match reader.read_line(&mut response) {
            Ok(n) if n > 0 => {
                let line = response.trim().to_string();
                println!("Tool response: {}", line);
                if line.contains("[AUNIC] pong") {
                    println!("Successfully received pong response with identifier");
                    found_pong = true;
                    break;
                }
                response.clear();
            },
            Ok(_) => {
                println!("No more input");
                break;
            },
            Err(e) => {
                println!("Error reading response: {}", e);
                break;
            }
        }
    }
    
    // 验证是否收到了带有标识符的pong响应
    assert!(found_pong, "Should receive pong response with identifier");
    
    // 发送exit消息
    println!("Sending exit message...");
    writeln!(stdin, "exit").expect("Failed to write to stdin");
    stdin.flush().expect("Failed to flush stdin");
    
    // 等待工具退出
    println!("Waiting for tool to exit...");
    match child.wait() {
        Ok(status) => println!("Tool exited with status: {}", status),
        Err(e) => println!("Error waiting for tool: {}", e),
    }
    
    println!("Direct communication test completed");
}
