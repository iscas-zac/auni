#!/usr/bin/env python3
import sys
import grpc
import queue
import aunic_pb2
import aunic_pb2_grpc

class ToolAWorker:
    def __init__(self, port):
        self.port = port
        self.worker_id = "tool_a"
        self.channel = None
        self.stub = None
        self.state = {}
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
        except grpc.RpcError:
            pass

    def _handle_message(self, msg):
        print(f"[{self.worker_id}] Received: trace_id={msg.trace_id}", flush=True)

        if msg.HasField('start_task'):
            cmd = msg.start_task
            self._handle_start_task(msg.trace_id, cmd.interaction_type, dict(cmd.parameters))
        elif msg.HasField('resume_task'):
            cmd = msg.resume_task
            self._handle_resume_task(msg.trace_id, cmd.target_function)
        elif msg.HasField('shutdown'):
            print(f"[{self.worker_id}] Shutdown: {msg.shutdown.reason}", flush=True)
            self.outgoing_queue.put(None)
            sys.exit(0)

    def _handle_start_task(self, trace_id, interaction_type, parameters):
        if interaction_type == 'compute':
            context = parameters.get('input', 'initial')

            if context == 'initial':
                result = 'A1'
                self.state[trace_id] = {'step': 1, 'value': result}
                print(f"[{self.worker_id}] Step 1: computed {result}", flush=True)

                yield_msg = aunic_pb2.WorkerMessage(
                    worker_id=self.worker_id,
                )
                yield_field = getattr(yield_msg, 'yield')
                yield_field.CopyFrom(aunic_pb2.TaskYield(
                    trace_id=trace_id,
                    current_function="compute",
                    yield_reason=f"need_tool_b:process({result})"
                ))
                self.outgoing_queue.put(yield_msg)
                print(f"[{self.worker_id}] Sent YIELD, waiting for tool_b...", flush=True)
            else:
                result = f'A_unknown_{context}'
                print(f"[{self.worker_id}] Unknown context: {context}, returning {result}", flush=True)

                completed = aunic_pb2.WorkerMessage(
                    worker_id=self.worker_id,
                    completed=aunic_pb2.TaskCompleted(
                        trace_id=trace_id,
                        success=True,
                        simple_text=result
                    )
                )
                self.outgoing_queue.put(completed)
        else:
            print(f"[{self.worker_id}] Unknown interaction: {interaction_type}", flush=True)

    def _handle_resume_task(self, trace_id, target_function):
        print(f"[{self.worker_id}] RESUMED: {trace_id} -> {target_function}", flush=True)

        parts = target_function.split(':')
        interaction = parts[0] if parts else ''
        params = parts[1:] if len(parts) > 1 else []

        if interaction == 'compute':
            context = params[0] if params else 'unknown'

            result = 'A2'
            self.state[trace_id] = {'step': 3, 'value': result}
            print(f"[{self.worker_id}] Step 3: computed {result} after {context}", flush=True)

            completed = aunic_pb2.WorkerMessage(
                worker_id=self.worker_id,
                completed=aunic_pb2.TaskCompleted(
                    trace_id=trace_id,
                    success=True,
                    simple_text=result
                )
            )
            self.outgoing_queue.put(completed)
            print(f"[{self.worker_id}] Sent completed: {result}", flush=True)
        else:
            result = f'A_resume_unknown_{target_function}'
            completed = aunic_pb2.WorkerMessage(
                worker_id=self.worker_id,
                completed=aunic_pb2.TaskCompleted(
                    trace_id=trace_id,
                    success=True,
                    simple_text=result
                )
            )
            self.outgoing_queue.put(completed)

def main():
    port = 50051
    for arg in sys.argv[1:]:
        if arg.startswith('--port='):
            port = int(arg.split('=')[1])

    print(f"[tool_a] Starting on port {port}", flush=True)
    worker = ToolAWorker(port)

    try:
        worker.run()
    except KeyboardInterrupt:
        print("[tool_a] Interrupted", flush=True)

if __name__ == '__main__':
    main()
