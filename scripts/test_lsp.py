#!/usr/bin/env python3
import json
import subprocess
import sys
import time

# 启动LSP服务器进程
server_process = subprocess.Popen(
    ["./aunic/target/debug/aunic"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
    text=True
)

# 给服务器一些启动时间
time.sleep(0.5)

def send_message(process, msg):
    """发送消息到LSP服务器"""
    try:
        content = json.dumps(msg)
        header = f"Content-Length: {len(content)}\r\n\r\n"
        process.stdin.write(header + content)
        process.stdin.flush()
        print(f"发送消息: {msg['method']}")
    except Exception as e:
        print(f"发送消息失败: {e}")

def receive_message(process, timeout=2):
    """从LSP服务器接收消息，带超时处理"""
    import select
    
    # 等待stdout可读
    ready, _, _ = select.select([process.stdout], [], [], timeout)
    if not ready:
        print("接收消息超时")
        return None
    
    try:
        # 读取Content-Length头
        header = ""
        while True:
            line = process.stdout.readline()
            if not line:
                return None
            header += line
            if line == "\r\n":
                break
        
        # 解析Content-Length
        content_length = 0
        for part in header.split("\r\n"):
            if part.startswith("Content-Length:"):
                content_length = int(part.split(":")[1].strip())
                break
        
        # 读取内容
        content = process.stdout.read(content_length)
        return json.loads(content)
    except Exception as e:
        print(f"接收消息失败: {e}")
        return None

# 测试初始化请求
def test_initialize():
    print("测试初始化请求...")
    initialize_msg = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "processId": None,
            "rootUri": None,
            "capabilities": {}
        }
    }
    
    send_message(server_process, initialize_msg)
    response = receive_message(server_process)
    if response:
        print(f"初始化响应: {json.dumps(response, indent=2)}")
    else:
        print("未收到初始化响应")
    return response

# 测试hover请求
def test_hover():
    print("\n测试hover请求...")
    hover_msg = {
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/hover",
        "params": {
            "textDocument": {
                "uri": "file:///test.txt"
            },
            "position": {
                "line": 0,
                "character": 0
            }
        }
    }
    
    send_message(server_process, hover_msg)
    response = receive_message(server_process)
    if response:
        print(f"hover响应: {json.dumps(response, indent=2)}")
    else:
        print("未收到hover响应")
    return response

# 测试关闭请求
def test_shutdown():
    print("\n测试关闭请求...")
    shutdown_msg = {
        "jsonrpc": "2.0",
        "id": 3,
        "method": "shutdown",
        "params": None
    }
    
    send_message(server_process, shutdown_msg)
    response = receive_message(server_process)
    if response:
        print(f"关闭响应: {json.dumps(response, indent=2)}")
    else:
        print("未收到关闭响应")
    return response

# 测试退出通知
def test_exit():
    print("\n测试退出通知...")
    exit_msg = {
        "jsonrpc": "2.0",
        "method": "exit",
        "params": None
    }
    
    send_message(server_process, exit_msg)
    # 退出通知不需要响应

def check_server_stderr():
    """检查服务器的标准错误输出"""
    try:
        stderr = server_process.stderr.read()
        if stderr:
            print(f"服务器错误输出: {stderr}")
    except Exception as e:
        print(f"读取服务器错误输出失败: {e}")

def main():
    try:
        test_initialize()
        test_hover()
        test_shutdown()
        test_exit()
        
        # 等待服务器处理退出
        time.sleep(1)
        
        # 检查服务器是否已退出
        if server_process.poll() is None:
            print("服务器仍在运行，正在终止...")
            server_process.terminate()
            try:
                server_process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                print("终止超时，正在强制杀死...")
                server_process.kill()
        else:
            print(f"服务器已退出，退出码: {server_process.returncode}")
            
        # 检查服务器错误输出
        check_server_stderr()
        
    finally:
        # 确保服务器进程被终止
        if server_process.poll() is None:
            server_process.kill()

if __name__ == "__main__":
    main()
