import socket
import json
import subprocess
import os

SERVER_HOST = "127.0.0.1"
SERVER_PORT = 8080


class DataClient:
    def __init__(self, host: str = SERVER_HOST, port: int = SERVER_PORT):
        self.host = host
        self.port = port

    def send_request(self, data: dict) -> dict:
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.connect((self.host, self.port))
        sock.sendall(json.dumps(data).encode())
        response = sock.recv(4096)
        sock.close()
        return json.loads(response.decode())

    def fetch_and_process(self, query: str) -> dict:
        result = self.send_request({"action": "query", "query": query})
        return self.post_process(result)

    def post_process(self, data: dict) -> dict:
        processed = {"original": data, "processed": True}
        return processed

    def run_analysis_script(self, input_file: str) -> str:
        result = subprocess.run(
            ["python", "analyze.py", input_file],
            capture_output=True, text=True
        )
        return result.stdout

    def run_shell_command(self, cmd: str) -> str:
        return os.system(f"echo {cmd}")


def main():
    client = DataClient()
    response = client.fetch_and_process("test_query")
    print(response)

    output = client.run_analysis_script("data.csv")
    print(output)


if __name__ == "__main__":
    main()
