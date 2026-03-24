#!/usr/bin/env python3
import sys
import grpc
import queue
import aunic_pb2
import aunic_pb2_grpc

class ToolBWorker:
    def __init__(self, port):
        self.port = port
        self.worker_id = "tool_b"
        self.channel = None
        self.stub = None
        self.outgoing_queue = queue.Queue()
        
    def run(self):
        self.channel = grpc.insecure_channel(f'127.0.0.1:{self.port}')
        self.stub = aunic_pb2_grpc.AnalysisOrchestratorStub(self.channel)
        
        ready = aunic_pb2.WorkerMessage(
            worker_id=self.worker_id,
            ready=aunic_pb2.WorkerReady(
                engine_version="1.0.0",
                max_concurrrent_tasks=1
            )
        )
        self.outgoing_queue.put(ready)
        print(f"[{self.worker_id}] Sent ready message", flush=True)
        
        def message_generator():
            while True:
                msg = self.outgoing_queue.get()
                if msg is None:
                    break
                yield msg
        
        responses = self.stub.ConnectWorker(message_generator())
        
        try:
            for msg in responses:
                self._handle_message(msg)
        except grpc.RpcError as e:
            print(f"[{self.worker_id}] Stream ended: {e}", flush=True)
    
    def _handle_message(self, msg):
        print(f"[{self.worker_id}] Received: trace_id={msg.trace_id}", flush=True)
        
        if msg.HasField('start_task'):
            cmd = msg.start_task
            self._handle_start_task(msg.trace_id, cmd.function_signature)
        elif msg.HasField('resume_task'):
            cmd = msg.resume_task
            self._handle_resume_task(msg.trace_id, cmd.target_function)
        elif msg.HasField('shutdown'):
            print(f"[{self.worker_id}] Shutdown: {msg.shutdown.reason}", flush=True)
            self.outgoing_queue.put(None)
            sys.exit(0)
    
    def _handle_start_task(self, trace_id, function_signature):
        parts = function_signature.split(':')
        interaction = parts[0]
        params = parts[1:] if len(parts) > 1 else []
        
        if interaction == 'process':
            input_value = params[0] if params else 'default'
            result = f'B1(from_{input_value})'
            print(f"[{self.worker_id}] Step 2: processed {input_value} -> {result}", flush=True)
            
            completed = aunic_pb2.WorkerMessage(
                worker_id=self.worker_id,
                completed=aunic_pb2.TaskCompleted(
                    analyzed_function=f"{trace_id}:{result}"
                )
            )
            self.outgoing_queue.put(completed)
            print(f"[{self.worker_id}] Sent completed: {result}", flush=True)
        else:
            print(f"[{self.worker_id}] Unknown interaction: {interaction}", flush=True)
    
    def _handle_resume_task(self, trace_id, target_function):
        print(f"[{self.worker_id}] Resume task: {trace_id} -> {target_function}", flush=True)

def main():
    port = 50051
    for arg in sys.argv[1:]:
        if arg.startswith('--port='):
            port = int(arg.split('=')[1])
    
    print(f"[tool_b] Starting on port {port}", flush=True)
    worker = ToolBWorker(port)
    
    try:
        worker.run()
    except KeyboardInterrupt:
        print("[tool_b] Interrupted", flush=True)

if __name__ == '__main__':
    main()
