#include "aunic_worker.h"

namespace aunic {

std::unique_ptr<TaskCompleted> AunicWorkerBase::dispatchTask(
    const std::string& traceId,
    const std::string& interactionType,
    const std::map<std::string, std::string>& parameters,
    TaskContext& context) {

    for (auto& handler : handlers_) {
        if (handler->canHandle(interactionType)) {
            return handler->handle(traceId, interactionType, parameters, context);
        }
    }

    return handleTask(traceId, interactionType, parameters, context);
}

void AunicWorkerBase::start() {
    running_ = true;

    logger_->info("Starting worker: " + worker_id_ + " connecting to " + host_ + ":" + std::to_string(port_));

    channel_ = grpc::CreateChannel(
        host_ + ":" + std::to_string(port_),
        grpc::InsecureChannelCredentials()
    );

    stub_ = AnalysisOrchestrator::NewStub(channel_);

    grpc::ClientContext context;
    stream_ = stub_->ConnectWorker(&context);

    WorkerMessage readyMsg;
    readyMsg.set_worker_id(worker_id_);
    auto* ready = readyMsg.mutable_ready();
    ready->set_engine_version(getEngineVersion());
    ready->set_max_concurrrent_tasks(getMaxConcurrentTasks());

    stream_->Write(readyMsg);
    logger_->info("Sent ready message");

    processMessages();
}

void AunicWorkerBase::processMessages() {
    OrchestrationMessage message;

    while (running_ && stream_->Read(&message)) {
        std::string traceId = message.trace_id();

        if (message.has_start_task()) {
            handleStartTask(traceId, message.start_task());
        } else if (message.has_resume_task()) {
            handleResumeTask(traceId, message.resume_task());
        } else if (message.has_shutdown()) {
            logger_->info("Shutdown: " + message.shutdown().reason());
            running_ = false;
            break;
        }
    }

    stream_->WritesDone();
    grpc::Status status = stream_->Finish();
    logger_->info("Worker stopped, status: " + status.error_message());
}

void AunicWorkerBase::handleStartTask(const std::string& traceId, const StartTaskCommand& cmd) {
    try {
        TaskContext context(*this, traceId, logger_);
        std::map<std::string, std::string> parameters;
        for (const auto& pair : cmd.parameters()) {
            parameters[pair.first] = pair.second;
        }

        std::unique_ptr<TaskCompleted> result = dispatchTask(traceId, cmd.interaction_type(), parameters, context);
        sendCompleted(traceId, std::move(result));
    } catch (const std::exception& e) {
        logger_->error("Task execution failed: " + std::string(e.what()));
        auto result = std::make_unique<TaskCompleted>();
        result->set_success(false);
        result->set_error_message("ERROR: " + std::string(e.what()));
        sendCompleted(traceId, std::move(result));
    }
}

void AunicWorkerBase::handleResumeTask(const std::string& traceId, const ResumeTaskCommand& cmd) {
    logger_->info("ResumeTask not implemented for: " + cmd.target_function());
    auto result = std::make_unique<TaskCompleted>();
    result->set_success(false);
    result->set_error_message("RESUME_NOT_IMPLEMENTED");
    sendCompleted(traceId, std::move(result));
}

void AunicWorkerBase::sendCompleted(const std::string& traceId, std::unique_ptr<TaskCompleted> result) {
    if (!running_ || !stream_) {
        return;
    }

    result->set_trace_id(traceId);

    WorkerMessage msg;
    msg.set_worker_id(worker_id_);
    msg.mutable_completed()->CopyFrom(*result);

    stream_->Write(msg);
    logger_->info("Sent completed message, trace_id: " + traceId);
}

void AunicWorkerBase::sendGraphFragment(const std::string& traceId, const std::vector<Node>& nodes, const std::vector<Edge>& edges) {
    if (!running_ || !stream_) {
        return;
    }

    WorkerMessage msg;
    msg.set_worker_id(worker_id_);

    auto* fragment = msg.mutable_fragment();
    fragment->set_trace_id(traceId);
    for (const auto& node : nodes) {
        fragment->add_nodes()->CopyFrom(node);
    }
    for (const auto& edge : edges) {
        fragment->add_edges()->CopyFrom(edge);
    }

    stream_->Write(msg);
    logger_->info("Sent graph fragment, trace_id: " + traceId + ", nodes: " + std::to_string(nodes.size()) + ", edges: " + std::to_string(edges.size()));
}

void AunicWorkerBase::sendYield(const std::string& traceId, const std::string& currentFunction, const std::string& yieldReason) {
    if (!running_ || !stream_) {
        return;
    }

    WorkerMessage msg;
    msg.set_worker_id(worker_id_);

    auto* yield = msg.mutable_yield();
    yield->set_trace_id(traceId);
    yield->set_current_function(currentFunction);
    yield->set_yield_reason(yieldReason);

    stream_->Write(msg);
    logger_->info("Sent yield message, trace_id: " + traceId + ", reason: " + yieldReason);
}

void AunicWorkerBase::sendLog(WorkerLog::LogLevel level, const std::string& message) {
    if (!running_ || !stream_) {
        return;
    }

    WorkerMessage msg;
    msg.set_worker_id(worker_id_);

    auto* log = msg.mutable_log();
    log->set_level(level);
    log->set_message(message);

    stream_->Write(msg);
}

void AunicWorkerBase::shutdown() {
    running_ = false;
    logger_->info("Shutting down worker: " + worker_id_);

    if (stream_) {
        stream_->WritesDone();
    }
}

void TaskContext::sendGraphFragment(const std::vector<Node>& nodes, const std::vector<Edge>& edges) {
    if (worker_) {
        worker_->sendGraphFragment(trace_id_, nodes, edges);
    }
}

} // namespace aunic