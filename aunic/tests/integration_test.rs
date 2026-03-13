use std::process::{Command, Stdio};
use std::io::{BufReader, BufRead, Write};
use std::time::Duration;
use std::thread;

#[tokio::test]
async fn test_java_pingpong_tool() {
    // 首先使用Maven复制所有依赖到lib目录
    let mut copy_deps = Command::new("pixi")
        .args(["run", "mvn", "-f", "../auni-java/pom.xml", "dependency:copy-dependencies", "-DoutputDirectory=../auni-java/target/lib"])
        .spawn()
        .expect("Failed to copy dependencies");
    
    let copy_status = copy_deps.wait().expect("Failed to wait for dependency copy");
    assert!(copy_status.success(), "Failed to copy dependencies");

    // 构建classpath，包含classes目录和所有依赖
    let classpath = "../auni-java/target/classes:../auni-java/target/lib/*";

    // 启动Java PingPongTool
    let mut child = Command::new("java")
        .args(["-cp", classpath, "com.aunic.tools.PingPongTool"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Failed to start Java PingPongTool");

    // 等待工具启动
    thread::sleep(Duration::from_secs(1));

    // 获取标准输入、输出和错误
    let mut stdin = child.stdin.take().expect("Failed to get stdin");
    let stdout = child.stdout.take().expect("Failed to get stdout");
    let stderr = child.stderr.take().expect("Failed to get stderr");
    
    // 启动线程读取标准输出
    let stdout_thread = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut lines = Vec::new();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            lines.push(line.clone());
            line.clear();
        }
        lines
    });

    // 启动线程读取标准错误
    let stderr_thread = thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut lines = Vec::new();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            lines.push(line.clone());
            line.clear();
        }
        lines
    });

    // 发送ping请求
    println!("Sending ping request...");
    let ping_request = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    match writeln!(stdin, "{}", ping_request) {
        Ok(_) => println!("Successfully wrote ping request"),
        Err(e) => panic!("Failed to write to stdin: {}", e),
    }
    match stdin.flush() {
        Ok(_) => println!("Successfully flushed stdin"),
        Err(e) => panic!("Failed to flush stdin: {}", e),
    }

    // 等待响应
    thread::sleep(Duration::from_secs(1));

    // 发送stop请求
    println!("Sending stop request...");
    let stop_request = r#"{"jsonrpc":"2.0","id":2,"method":"stop"}"#;
    match writeln!(stdin, "{}", stop_request) {
        Ok(_) => println!("Successfully wrote stop request"),
        Err(e) => panic!("Failed to write to stdin: {}", e),
    }
    match stdin.flush() {
        Ok(_) => println!("Successfully flushed stdin"),
        Err(e) => panic!("Failed to flush stdin: {}", e),
    }

    // 等待进程退出
    let status = child.wait().expect("Failed to wait for child process");
    println!("Java PingPongTool exited with status: {}", status);

    // 收集输出
    let stdout_output = stdout_thread.join().expect("Failed to join stdout thread");
    let stderr_output = stderr_thread.join().expect("Failed to join stderr thread");

    // 打印输出
    println!("STDOUT:");
    for line in stdout_output {
        print!("{}", line);
    }
    println!("STDERR:");
    for line in stderr_output {
        print!("{}", line);
    }

    // 验证进程正常退出
    assert!(status.success());
}
