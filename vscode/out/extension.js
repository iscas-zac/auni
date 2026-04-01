"use strict";
var __createBinding = (this && this.__createBinding) || (Object.create ? (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    var desc = Object.getOwnPropertyDescriptor(m, k);
    if (!desc || ("get" in desc ? !m.__esModule : desc.writable || desc.configurable)) {
      desc = { enumerable: true, get: function() { return m[k]; } };
    }
    Object.defineProperty(o, k2, desc);
}) : (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    o[k2] = m[k];
}));
var __setModuleDefault = (this && this.__setModuleDefault) || (Object.create ? (function(o, v) {
    Object.defineProperty(o, "default", { enumerable: true, value: v });
}) : function(o, v) {
    o["default"] = v;
});
var __importStar = (this && this.__importStar) || (function () {
    var ownKeys = function(o) {
        ownKeys = Object.getOwnPropertyNames || function (o) {
            var ar = [];
            for (var k in o) if (Object.prototype.hasOwnProperty.call(o, k)) ar[ar.length] = k;
            return ar;
        };
        return ownKeys(o);
    };
    return function (mod) {
        if (mod && mod.__esModule) return mod;
        var result = {};
        if (mod != null) for (var k = ownKeys(mod), i = 0; i < k.length; i++) if (k[i] !== "default") __createBinding(result, mod, k[i]);
        __setModuleDefault(result, mod);
        return result;
    };
})();
Object.defineProperty(exports, "__esModule", { value: true });
exports.activate = activate;
exports.deactivate = deactivate;
const vscode = __importStar(require("vscode"));
const path = __importStar(require("path"));
const fs = __importStar(require("fs"));
const node_1 = require("vscode-languageclient/node");
const WorkerStatusChangedNotification = new node_1.NotificationType('aunic/workerStatusChanged');
let client;
let outputChannel;
let traceChannel;
let workersProvider;
let tasksProvider;
function getServerPath() {
    const config = vscode.workspace.getConfiguration('aunic');
    const configPath = config.get('serverPath');
    if (configPath && fs.existsSync(configPath)) {
        return configPath;
    }
    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;
        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'aunic'),
            path.join(workspaceRoot, 'target', 'debug', 'aunic'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'aunic'),
        ];
        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/aunic',
    ];
    for (const p of absolutePaths) {
        if (fs.existsSync(p)) {
            return p;
        }
    }
    return null;
}
function log(message) {
    const timestamp = new Date().toISOString();
    if (outputChannel) {
        outputChannel.appendLine(`[${timestamp}] ${message}`);
    }
    console.log(message);
}
class WorkersTreeDataProvider {
    constructor() {
        this._onDidChangeTreeData = new vscode.EventEmitter();
        this.onDidChangeTreeData = this._onDidChangeTreeData.event;
        this.workers = [];
    }
    refresh(workers) {
        this.workers = workers;
        this._onDidChangeTreeData.fire();
    }
    getTreeItem(element) {
        return element;
    }
    getChildren(element) {
        if (element) {
            return Promise.resolve([]);
        }
        if (this.workers.length === 0) {
            return Promise.resolve([new WorkerItem('(No workers available)', vscode.TreeItemCollapsibleState.None, true)]);
        }
        return Promise.resolve(this.workers.map(w => new WorkerItem(w, vscode.TreeItemCollapsibleState.None)));
    }
}
class WorkerItem extends vscode.TreeItem {
    constructor(label, collapsibleState, isEmpty = false) {
        super(label, collapsibleState);
        this.label = label;
        this.collapsibleState = collapsibleState;
        this.isEmpty = isEmpty;
        if (isEmpty) {
            this.contextValue = 'empty';
            this.iconPath = new vscode.ThemeIcon('info');
        }
        else {
            this.contextValue = 'worker';
            this.iconPath = new vscode.ThemeIcon('server');
        }
    }
}
class TasksTreeDataProvider {
    constructor() {
        this._onDidChangeTreeData = new vscode.EventEmitter();
        this.onDidChangeTreeData = this._onDidChangeTreeData.event;
        this.tasks = new Map();
    }
    addTask(traceId, workerId, interaction) {
        this.tasks.set(traceId, {
            traceId,
            workerId,
            interaction,
            startTime: new Date()
        });
        this._onDidChangeTreeData.fire();
    }
    removeTask(traceId) {
        this.tasks.delete(traceId);
        this._onDidChangeTreeData.fire();
    }
    getTreeItem(element) {
        return element;
    }
    getChildren(element) {
        if (element) {
            return Promise.resolve([]);
        }
        if (this.tasks.size === 0) {
            return Promise.resolve([new TaskItem('(No active tasks)', vscode.TreeItemCollapsibleState.None, true)]);
        }
        const items = Array.from(this.tasks.values()).map(task => new TaskItem(`${task.interaction} (${task.workerId})`, vscode.TreeItemCollapsibleState.None, false, task.traceId));
        return Promise.resolve(items);
    }
}
class TaskItem extends vscode.TreeItem {
    constructor(label, collapsibleState, isEmpty = false, traceId) {
        super(label, collapsibleState);
        this.label = label;
        this.collapsibleState = collapsibleState;
        this.isEmpty = isEmpty;
        this.traceId = traceId;
        if (isEmpty) {
            this.contextValue = 'empty';
            this.iconPath = new vscode.ThemeIcon('info');
        }
        else {
            this.contextValue = 'task';
            this.iconPath = new vscode.ThemeIcon('sync~spin');
            this.tooltip = `Trace ID: ${traceId}`;
        }
    }
}
async function fetchWorkers() {
    if (!client) {
        return [];
    }
    try {
        const result = await client.sendRequest('workspace/executeCommand', {
            command: 'aunic/listWorkers'
        });
        if (result && result.workers && Array.isArray(result.workers)) {
            return result.workers;
        }
        return [];
    }
    catch (error) {
        log(`Failed to fetch workers: ${error}`);
        return [];
    }
}
async function activate(context) {
    var _a;
    outputChannel = vscode.window.createOutputChannel('Aunic LSP Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic LSP Trace');
    context.subscriptions.push(outputChannel, traceChannel);
    outputChannel.show(true);
    workersProvider = new WorkersTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicWorkers', {
        treeDataProvider: workersProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(treeView);
    tasksProvider = new TasksTreeDataProvider();
    const tasksTreeView = vscode.window.createTreeView('aunicTasks', {
        treeDataProvider: tasksProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(tasksTreeView);
    const refreshCommand = vscode.commands.registerCommand('aunic.refreshWorkers', async () => {
        const workers = await fetchWorkers();
        workersProvider.refresh(workers);
        vscode.window.showInformationMessage(`Refreshed workers: ${workers.length} found`);
    });
    context.subscriptions.push(refreshCommand);
    log('=== Aunic extension is activating ===');
    vscode.window.showInformationMessage('Aunic is activating...');
    const serverPath = getServerPath();
    if (!serverPath) {
        log('ERROR: Server not found');
        vscode.window.showErrorMessage('Aunic server not found. Please build it first with: pixi run cargo build');
        return;
    }
    log(`Using server at: ${serverPath}`);
    const serverArgs = ((_a = process.env['AUNIC_SERVER_ARGS']) === null || _a === void 0 ? void 0 : _a.split(' ')) || [];
    const serverOptions = {
        run: {
            command: serverPath,
            args: serverArgs,
            transport: node_1.TransportKind.stdio
        },
        debug: {
            command: serverPath,
            args: serverArgs,
            transport: node_1.TransportKind.stdio,
            options: {
                env: { ...process.env, RUST_LOG: 'debug' }
            }
        }
    };
    const middleware = {
        sendRequest: async (type, param, token, next) => {
            const method = typeof type === 'string' ? type : type.method;
            log(`>>> SEND REQUEST: ${method}`);
            log(`    params: ${JSON.stringify(param, null, 2)}`);
            try {
                const result = await next(type, param, token);
                log(`<<< RESPONSE for ${method}: ${JSON.stringify(result, null, 2)}`);
                return result;
            }
            catch (error) {
                log(`<<< ERROR for ${method}: ${error}`);
                throw error;
            }
        },
        handleDiagnostics: (uri, diagnostics, next) => {
            log(`<<< DIAGNOSTICS for ${uri}: ${diagnostics.length} items`);
            return next(uri, diagnostics);
        },
        didOpen: (document, next) => {
            log(`>>> DID OPEN: ${document.uri.toString()} (${document.getText().length} chars)`);
            return next(document);
        },
        didChange: (event, next) => {
            log(`>>> DID CHANGE: ${event.document.uri.toString()}`);
            return next(event);
        },
        didClose: (document, next) => {
            log(`>>> DID CLOSE: ${document.uri.toString()}`);
            return next(document);
        },
        provideHover: async (document, position, token, next) => {
            log(`>>> HOVER REQUEST at ${document.uri.toString()}:${position.line}:${position.character}`);
            log(`    document text length: ${document.getText().length}`);
            try {
                const result = await next(document, position, token);
                if (result) {
                    log(`<<< HOVER RESULT: ${JSON.stringify(result)}`);
                }
                else {
                    log(`<<< HOVER RESULT: null`);
                }
                return result;
            }
            catch (error) {
                log(`<<< HOVER ERROR: ${error}`);
                throw error;
            }
        },
    };
    const clientOptions = {
        documentSelector: [
            { scheme: 'file', language: 'plaintext' },
            { scheme: 'file', language: 'markdown' },
            { scheme: 'file', language: 'rust' },
            { scheme: 'file', language: 'python' },
            { scheme: 'file', language: 'java' },
            { scheme: 'file', language: 'javascript' },
            { scheme: 'file', language: 'typescript' },
        ],
        outputChannel: traceChannel,
        traceOutputChannel: traceChannel,
        middleware: middleware,
    };
    client = new node_1.LanguageClient('aunic', 'Aunic Language Server', serverOptions, clientOptions);
    client.onDidChangeState((event) => {
        log(`Client state changed: ${event.oldState} -> ${event.newState}`);
        if (event.newState === 2) {
            setTimeout(async () => {
                const workers = await fetchWorkers();
                workersProvider.refresh(workers);
            }, 1000);
        }
    });
    try {
        log('Starting client...');
        await client.start();
        log('Client started successfully!');
        // Listen for worker status change notifications
        client.onNotification(WorkerStatusChangedNotification, (params) => {
            log(`Received worker status change: ${JSON.stringify(params)}`);
            // Handle different event types
            if (params.TaskStarted) {
                const { trace_id, worker_id, interaction } = params.TaskStarted;
                log(`Task started: ${trace_id} on ${worker_id}`);
                tasksProvider.addTask(trace_id, worker_id, interaction);
            }
            else if (params.TaskCompleted) {
                const { trace_id } = params.TaskCompleted;
                log(`Task completed: ${trace_id}`);
                tasksProvider.removeTask(trace_id);
            }
            else if (params.TaskFailed) {
                const { trace_id } = params.TaskFailed;
                log(`Task failed: ${trace_id}`);
                tasksProvider.removeTask(trace_id);
            }
            else {
                // Refresh workers list for other status changes
                fetchWorkers().then(workers => {
                    workersProvider.refresh(workers);
                });
            }
        });
        log('Notification listener registered');
        vscode.window.showInformationMessage('Aunic started! Hover over any document to see character count.');
    }
    catch (error) {
        log(`Failed to start client: ${error}`);
        vscode.window.showErrorMessage(`Failed to start Aunic: ${error}`);
        client = undefined;
    }
}
async function deactivate() {
    log('Deactivating Aunic...');
    if (client) {
        log('Stopping LSP client...');
        await client.stop();
        client = undefined;
    }
    log('Aunic deactivated');
}
