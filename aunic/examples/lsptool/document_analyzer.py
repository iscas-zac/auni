#!/usr/bin/env python3
import sys
import grpc
import queue
import aunic_pb2
import aunic_pb2_grpc

class DocumentAnalyzer:
    def __init__(self, port):
        self.port = port
        self.worker_id = "document_analyzer"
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
        except grpc.RpcError:
            pass
    
    def _handle_message(self, msg):
        if msg.HasField('start_task'):
            cmd = msg.start_task
            self._handle_start_task(msg.trace_id, cmd.function_signature)
        elif msg.HasField('resume_task'):
            cmd = msg.resume_task
            self._handle_resume_task(msg.trace_id, cmd.target_function)
        elif msg.HasField('shutdown'):
            self.outgoing_queue.put(None)
            sys.exit(0)
    
    def _handle_start_task(self, trace_id, function_signature):
        parts = function_signature.split(':')
        interaction = parts[0]
        params = parts[1:] if len(parts) > 1 else []
        
        if interaction == 'count_chars':
            result = self._count_chars(params)
        else:
            result = f'Unknown interaction: {interaction}'
        
        completed = aunic_pb2.WorkerMessage(
            worker_id=self.worker_id,
            completed=aunic_pb2.TaskCompleted(
                trace_id=trace_id,
                result=result
            )
        )
        self.outgoing_queue.put(completed)
    
    def _handle_resume_task(self, trace_id, target_function):
        result = f'Resumed: {target_function}'
        completed = aunic_pb2.WorkerMessage(
            worker_id=self.worker_id,
            completed=aunic_pb2.TaskCompleted(
                trace_id=trace_id,
                result=result
            )
        )
        self.outgoing_queue.put(completed)
    
    def _count_chars(self, params):
        if not params:
            return "0"
        
        doc_text = params[0]
        char_count = len(doc_text) - 3
        
        print(f"[DOCUMENT_ANALYZER] Received text with {len(doc_text)} characters")
        print(f"[DOCUMENT_ANALYZER] Calculated result: {char_count} (original: {len(doc_text)} - 3)")
        
        return str(char_count)

def main():
    port = 50051
    for arg in sys.argv[1:]:
        if arg.startswith('--port='):
            port = int(arg.split('=')[1])
    
    worker = DocumentAnalyzer(port)
    
    try:
        worker.run()
    except KeyboardInterrupt:
        pass

if __name__ == '__main__':
    main()
