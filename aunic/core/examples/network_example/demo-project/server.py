import socket
import threading
import json

SERVER_PORT = 8080
BIND_HOST = "0.0.0.0"


class DataServer:
    def __init__(self, host: str = BIND_HOST, port: int = SERVER_PORT):
        self.host = host
        self.port = port
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.running = False

    def start(self):
        self.sock.bind((self.host, self.port))
        self.sock.listen(5)
        self.running = True
        print(f"Server listening on {self.host}:{self.port}")
        while self.running:
            conn, addr = self.sock.accept()
            thread = threading.Thread(target=self.handle_client, args=(conn, addr))
            thread.start()

    def handle_client(self, conn: socket.socket, addr: tuple):
        data = conn.recv(4096)
        response = self.process_request(data)
        conn.sendall(json.dumps(response).encode())
        conn.close()

    def process_request(self, data: bytes) -> dict:
        try:
            request = json.loads(data.decode())
            return {"status": "ok", "data": request}
        except Exception as e:
            return {"status": "error", "message": str(e)}

    def stop(self):
        self.running = False
        self.sock.close()


if __name__ == "__main__":
    server = DataServer()
    server.start()
