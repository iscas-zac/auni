#pragma once

#include "generated/aunic.grpc.pb.h"
#include <grpcpp/grpcpp.h>

#include <string>
#include <vector>
#include <map>
#include <memory>
#include <atomic>
#include <mutex>
#include <fstream>
#include <chrono>
#include <iomanip>
#include <filesystem>

namespace aunic {

class WorkerConfig {
public:
    std::string worker_id;
    std::string host = "127.0.0.1";
    int port = 50051;
    std::string log_dir = "./logs";

    static WorkerConfig fromArgs(int argc, char** argv, const std::string& defaultWorkerId) {
        WorkerConfig config;
        config.worker_id = defaultWorkerId;

        for (int i = 1; i < argc; ++i) {
            std::string arg = argv[i];
            if (arg.substr(0, 7) == "--port=") {
                config.port = std::stoi(arg.substr(7));
            } else if (arg.substr(0, 8) == "--host=") {
                config.host = arg.substr(8);
            } else if (arg.substr(0, 12) == "--worker-id=") {
                config.worker_id = arg.substr(12);
            } else if (arg.substr(0, 10) == "--log-dir=") {
                config.log_dir = arg.substr(10);
            }
        }

        return config;
    }
};

class WorkerLogger {
private:
    std::string worker_id_;
    std::string log_dir_;
    std::ofstream log_file_;
    std::mutex mutex_;

public:
    WorkerLogger(const std::string& workerId, const std::string& logDir)
        : worker_id_(workerId), log_dir_(logDir) {
        std::filesystem::create_directories(logDir);
        std::string timestamp = []() {
            auto now = std::chrono::system_clock::now();
            auto time = std::chrono::system_clock::to_time_t(now);
            std::stringstream ss;
            ss << std::put_time(std::localtime(&time), "%Y%m%d_%H%M%S");
            return ss.str();
        }();
        log_file_.open(logDir + "/" + workerId + "_" + timestamp + ".log");
    }

    void log(const std::string& level, const std::string& message) {
        std::lock_guard<std::mutex> lock(mutex_);
        auto now = std::chrono::system_clock::now();
        auto time = std::chrono::system_clock::to_time_t(now);
        std::stringstream ss;
        ss << std::put_time(std::localtime(&time), "%Y-%m-%d %H:%M:%S")
           << " [" << level << "] [" << worker_id_ << "] " << message << std::endl;
        std::cerr << ss.str();
        if (log_file_.is_open()) {
            log_file_ << ss.str();
            log_file_.flush();
        }
    }

    void info(const std::string& message) { log("INFO", message); }
    void warn(const std::string& message) { log("WARN", message); }
    void error(const std::string& message) { log("ERROR", message); }
    void debug(const std::string& message) { log("DEBUG", message); }
};

class TaskContext {
private:
    class AunicWorkerBase& worker_;
    std::string trace_id_;
    std::shared_ptr<WorkerLogger> logger_;

public:
    TaskContext(class AunicWorkerBase& worker, const std::string& traceId, std::shared_ptr<WorkerLogger> logger)
        : worker_(worker), trace_id_(traceId), logger_(logger) {}

    const std::string& getTraceId() const { return trace_id_; }
    std::shared_ptr<WorkerLogger> getLogger() const { return logger_; }

    void logInfo(const std::string& message) { logger_->info("[trace=" + trace_id_ + "] " + message); }
    void logWarn(const std::string& message) { logger_->warn("[trace=" + trace_id_ + "] " + message); }
    void logError(const std::string& message) { logger_->error("[trace=" + trace_id_ + "] " + message); }

    void sendGraphFragment(const std::vector<Node>& nodes, const std::vector<Edge>& edges) {
        worker_.sendGraphFragment(trace_id_, nodes, edges);
    }
};

class TaskHandler {
public:
    virtual ~TaskHandler() = default;
    virtual bool canHandle(const std::string& interactionType) = 0;
    virtual std::unique_ptr<TaskCompleted> handle(
        const std::string& traceId,
        const std::string& interactionType,
        const std::map<std::string, std::string>& parameters,
        TaskContext& context) = 0;
};

class AunicWorkerBase {
protected:
    std::string worker_id_;
    std::string host_;
    int port_;
    std::shared_ptr<WorkerLogger> logger_;
    std::vector<std::unique_ptr<TaskHandler>> handlers_;

private:
    std::unique_ptr<grpc::ManagedChannel> channel_;
    std::unique_ptr<AnalysisOrchestrator::Stub> stub_;
    std::unique_ptr<grpc::ClientReaderWriter<WorkerMessage, OrchestrationMessage>> stream_;
    std::atomic<bool> running_{false};

protected:
    virtual std::string getEngineVersion() { return "auni-cpp-1.0.0"; }
    virtual int getMaxConcurrentTasks() { return 1; }

    virtual std::unique_ptr<TaskCompleted> handleTask(
        const std::string& traceId,
        const std::string& interactionType,
        const std::map<std::string, std::string>& parameters,
        TaskContext& context) {
        context.logWarn("No handler found for interaction: " + interactionType);
        auto result = std::make_unique<TaskCompleted>();
        result->set_success(false);
        result->set_error_message("UNKNOWN_INTERACTION: " + interactionType);
        return result;
    }

    std::unique_ptr<TaskCompleted> dispatchTask(
        const std::string& traceId,
        const std::string& interactionType,
        const std::map<std::string, std::string>& parameters,
        TaskContext& context);

public:
    AunicWorkerBase(const std::string& workerId, const std::string& host, int port, const std::string& logDir)
        : worker_id_(workerId), host_(host), port_(port), logger_(std::make_shared<WorkerLogger>(workerId, logDir)) {}

    AunicWorkerBase(const std::string& workerId, int port, const std::string& logDir)
        : AunicWorkerBase(workerId, "127.0.0.1", port, logDir) {}

    AunicWorkerBase& addHandler(std::unique_ptr<TaskHandler> handler) {
        handlers_.push_back(std::move(handler));
        return *this;
    }

    void start();

    void shutdown();

    bool isRunning() const { return running_; }

    void sendGraphFragment(const std::string& traceId, const std::vector<Node>& nodes, const std::vector<Edge>& edges);

protected:
    void sendCompleted(const std::string& traceId, std::unique_ptr<TaskCompleted> result);
    void sendYield(const std::string& traceId, const std::string& currentFunction, const std::string& yieldReason);
    void sendLog(WorkerLog::LogLevel level, const std::string& message);
    std::shared_ptr<WorkerLogger> getLogger() const { return logger_; }

private:
    void handleStartTask(const std::string& traceId, const StartTaskCommand& cmd);
    void handleResumeTask(const std::string& traceId, const ResumeTaskCommand& cmd);
    void processMessages();
};

} // namespace aunic
