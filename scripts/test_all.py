#!/usr/bin/env python3
import json
import subprocess
import sys
import time

class LspTest:
    def __init__(self, server_path="./aunic/target/debug/aunic"):
        self.server_path = server_path
        self.server_process = None
    
    def start_server(self):
        """启动LSP服务器进程"""
        print("正在启动LSP服务器...")
        try:
            self.server_process = subprocess.Popen(
                [self.server_path],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=False  # 使用二进制模式
            )
            # 给服务器一些启动时间
            time.sleep(0.5)
            
            # 检查服务器是否启动成功
            if self.server_process.poll() is not None:
                print("服务器启动失败")
                stderr = self.server_process.stderr.read()
                print(f"服务器错误输出: {stderr.decode('utf-8')}")
                return False
            print("服务器启动成功")
            return True
        except Exception as e:
            print(f"启动服务器失败: {e}")
            return False
    
    def send_message(self, msg):
        """发送消息到LSP服务器"""
        try:
            content = json.dumps(msg).encode('utf-8')
            header = b"Content-Length: " + str(len(content)).encode('utf-8') + b"\r\n\r\n"
            self.server_process.stdin.write(header + content)
            self.server_process.stdin.flush()
            print(f"发送消息: {msg.get('method', 'notification')}")
            return True
        except Exception as e:
            print(f"发送消息失败: {e}")
            return False
    
    def receive_message(self, timeout=2):
        """从LSP服务器接收消息，带超时处理"""
        import select
        
        # 等待stdout可读
        ready, _, _ = select.select([self.server_process.stdout], [], [], timeout)
        if not ready:
            print("接收消息超时")
            return None
        
        try:
            # 读取Content-Length头
            header = b""
            while True:
                line = self.server_process.stdout.readline()
                if not line:
                    return None
                header += line
                if line == b"\r\n":
                    break
            
            # 解析Content-Length
            content_length = 0
            for part in header.split(b"\r\n"):
                if part.startswith(b"Content-Length:"):
                    content_length = int(part.split(b":")[1].strip())
                    break
            
            # 读取内容
            content = self.server_process.stdout.read(content_length)
            return json.loads(content.decode('utf-8'))
        except Exception as e:
            print(f"接收消息失败: {e}")
            return None
    
    def test_initialize(self):
        """测试初始化请求"""
        print("\n=== 测试初始化请求 ===")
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
        
        if not self.send_message(initialize_msg):
            return False
        
        response = self.receive_message()
        if response:
            print(f"初始化响应: {json.dumps(response, indent=2)}")
            return True
        else:
            print("未收到初始化响应")
            return False
    
    def test_hover(self):
        """测试hover请求"""
        print("\n=== 测试hover请求 ===")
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
        
        if not self.send_message(hover_msg):
            return False
        
        response = self.receive_message()
        if response:
            print(f"hover响应: {json.dumps(response, indent=2)}")
            return True
        else:
            print("未收到hover响应")
            return False
    
    def test_ping(self):
        """测试ping请求"""
        print("\n=== 测试ping请求 ===")
        ping_msg = {
            "jsonrpc": "2.0",
            "id": 3,
            "method": "ping",
            "params": None
        }
        
        if not self.send_message(ping_msg):
            return False
        
        response = self.receive_message()
        if response:
            print(f"ping响应: {json.dumps(response, indent=2)}")
            return True
        else:
            print("未收到ping响应")
            return False
    
    def test_shutdown(self):
        """测试关闭请求"""
        print("\n=== 测试关闭请求 ===")
        shutdown_msg = {
            "jsonrpc": "2.0",
            "id": 4,
            "method": "shutdown",
            "params": None
        }
        
        if not self.send_message(shutdown_msg):
            return False
        
        response = self.receive_message()
        if response:
            print(f"关闭响应: {json.dumps(response, indent=2)}")
            return True
        else:
            print("未收到关闭响应")
            return False
    
    def test_exit(self):
        """测试退出通知"""
        print("\n=== 测试退出通知 ===")
        exit_msg = {
            "jsonrpc": "2.0",
            "method": "exit",
            "params": None
        }
        
        if not self.send_message(exit_msg):
            return False
        
        # 退出通知不需要响应
        print("退出通知发送成功")
        return True
    
    def check_server_stderr(self):
        """检查服务器的标准错误输出"""
        try:
            if self.server_process:
                stderr = self.server_process.stderr.read()
                if stderr:
                    print(f"服务器错误输出: {stderr.decode('utf-8')}")
        except Exception as e:
            print(f"读取服务器错误输出失败: {e}")
    
    def stop_server(self):
        """停止服务器进程"""
        if self.server_process:
            if self.server_process.poll() is None:
                print("服务器仍在运行，正在终止...")
                self.server_process.terminate()
                try:
                    self.server_process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    print("终止超时，正在强制杀死...")
                    self.server_process.kill()
            else:
                print(f"服务器已退出，退出码: {self.server_process.returncode}")
            
            # 检查服务器错误输出
            self.check_server_stderr()
            
            # 清空引用
            self.server_process = None
    
    def run_all_tests(self):
        """运行所有测试"""
        try:
            if not self.start_server():
                return False
            
            # 运行各个测试
            test_results = [
                self.test_initialize(),
                self.test_hover(),
                self.test_ping(),
                self.test_shutdown(),
                self.test_exit()
            ]
            
            # 等待服务器处理退出
            time.sleep(1)
            
            # 检查所有测试是否通过
            all_passed = all(test_results)
            if all_passed:
                print("\n=== 所有测试通过 ===")
            else:
                print("\n=== 部分测试失败 ===")
            
            return all_passed
        finally:
            # 确保服务器进程被终止
            self.stop_server()

def test_java_pingpong():
    """测试Java PingPongExample"""
    print("\n=== 测试Java PingPongExample ===")
    print("正在运行Java PingPongExample...")
    
    try:
        # 检查aunic二进制是否存在
        import os
        if not os.path.exists("./aunic/target/debug/aunic"):
            print("错误: aunic二进制文件不存在，请先构建Rust项目")
            return False
        
        # 进入auni-java目录，使用Maven编译和运行
        print("使用Maven编译Java项目...")
        build_result = subprocess.run(
            ["mvn", "clean", "compile"],
            cwd="./auni-java",
            capture_output=True,
            text=True
        )
        
        if build_result.returncode != 0:
            print("Java项目编译失败:")
            print(build_result.stderr)
            return False
        
        print("Java项目编译成功，运行PingPongExample...")
        run_result = subprocess.run(
            ["mvn", "exec:java"],
            cwd="./auni-java",
            capture_output=True,
            text=True
        )
        
        print("Java PingPongExample输出:")
        print(run_result.stdout)
        
        if run_result.stderr:
            print("Java PingPongExample错误:")
            print(run_result.stderr)
        
        if run_result.returncode == 0:
            print("\n=== Java PingPongExample测试通过 ===")
            return True
        else:
            print(f"\n=== Java PingPongExample测试失败，退出码: {run_result.returncode} ===")
            return False
    except Exception as e:
        print(f"运行Java PingPongExample失败: {e}")
        return False

def main():
    """主函数"""
    print("===== 开始测试LSP服务器和Java集成 =====")
    
    # 运行Rust LSP服务器测试
    lsp_test = LspTest()
    rust_test_result = lsp_test.run_all_tests()
    
    # 运行Java PingPongExample测试
    java_test_result = test_java_pingpong()
    
    # 总结测试结果
    print("\n===== 测试总结 =====")
    print(f"Rust LSP服务器测试: {'通过' if rust_test_result else '失败'}")
    print(f"Java PingPongExample测试: {'通过' if java_test_result else '失败'}")
    
    if rust_test_result and java_test_result:
        print("\n🎉 所有测试都通过了！")
        return 0
    else:
        print("\n❌ 部分测试失败，请检查错误信息。")
        return 1

if __name__ == "__main__":
    sys.exit(main())
