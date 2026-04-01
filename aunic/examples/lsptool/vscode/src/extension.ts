import * as vscode from 'vscode';
import * as path from 'path';
import * as fs from 'fs';
import {
    LanguageClient,
    LanguageClientOptions,
    ServerOptions,
    TransportKind,
    Middleware,
    NotificationType
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel;
let traceChannel: vscode.OutputChannel;
let workersProvider: WorkersTreeDataProvider;
let tasksProvider: TasksTreeDataProvider;

interface WorkerStatusChangedParams {
    [key: string]: any;
}

const WorkerStatusChangedNotification = new NotificationType<WorkerStatusChangedParams>('aunic/workerStatusChanged');

interface WorkerInfo {
    name: string;
    version: string;
    status: 'Online' | 'Offline';
    executable: string;
    args: string[];
    working_directory: string;
    interactions: string[];
}

function getServerPath(): string | null {
    const config = vscode.workspace.getConfiguration('aunicLspExample');
    const configPath = config.get<string>('serverPath');
    
    if (configPath && fs.existsSync(configPath)) {
        return configPath;
    }
    
    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;
        
        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'lsp_example'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'lsp_example'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'examples', 'lsp_example'),
        ];
        
        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }
    
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_example',
    ];
    
    for (const p of absolutePaths) {
        if (fs.existsSync(p)) {
            return p;
        }
    }
    
    return null;
}

function log(message: string): void {
    const timestamp = new Date().toISOString();
    if (outputChannel) {
        outputChannel.appendLine(`[${timestamp}] ${message}`);
    }
    console.log(message);
}

class WorkersTreeDataProvider implements vscode.TreeDataProvider<WorkerItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<WorkerItem | undefined | null | void> = new vscode.EventEmitter<WorkerItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<WorkerItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private workers: WorkerInfo[] = [];
    
    refresh(workers: WorkerInfo[]): void {
        this.workers = workers;
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: WorkerItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: WorkerItem): Thenable<WorkerItem[]> {
        if (!element) {
            if (this.workers.length === 0) {
                return Promise.resolve([new WorkerItem('(No workers available)', vscode.TreeItemCollapsibleState.None, 'empty')]);
            }
            return Promise.resolve(this.workers.map(w => new WorkerItem(
                w.name,
                vscode.TreeItemCollapsibleState.Collapsed,
                'worker',
                w.status,
                w
            )));
        }
        
        if (element.contextValue === 'worker' && element.workerInfo) {
            const info = element.workerInfo;
            const items: WorkerItem[] = [
                new WorkerItem(`Version: ${info.version}`, vscode.TreeItemCollapsibleState.None, 'detail'),
                new WorkerItem(`Status: ${info.status}`, vscode.TreeItemCollapsibleState.None, 'detail', info.status),
                new WorkerItem(`Executable: ${info.executable}`, vscode.TreeItemCollapsibleState.None, 'detail'),
                new WorkerItem(`Args: ${info.args.join(' ')}`, vscode.TreeItemCollapsibleState.None, 'detail'),
                new WorkerItem(`Working Dir: ${info.working_directory}`, vscode.TreeItemCollapsibleState.None, 'detail'),
            ];
            
            if (info.interactions.length > 0) {
                items.push(new WorkerItem(`Interactions:`, vscode.TreeItemCollapsibleState.Collapsed, 'interactions', undefined, info));
            } else {
                items.push(new WorkerItem(`Interactions: (none)`, vscode.TreeItemCollapsibleState.None, 'detail'));
            }
            
            return Promise.resolve(items);
        }
        
        if (element.contextValue === 'interactions' && element.workerInfo) {
            return Promise.resolve(
                element.workerInfo.interactions.map(
                    i => new WorkerItem(i, vscode.TreeItemCollapsibleState.None, 'interaction')
                )
            );
        }
        
        return Promise.resolve([]);
    }
}

class WorkerItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly contextValue: string,
        public readonly status?: 'Online' | 'Offline',
        public readonly workerInfo?: WorkerInfo
    ) {
        super(label, collapsibleState);
        
        if (contextValue === 'empty') {
            this.iconPath = new vscode.ThemeIcon('info');
        } else if (contextValue === 'worker') {
            if (status === 'Online') {
                this.iconPath = new vscode.ThemeIcon('check', new vscode.ThemeColor('charts.green'));
            } else {
                this.iconPath = new vscode.ThemeIcon('circle-slash', new vscode.ThemeColor('charts.red'));
            }
            this.description = status;
        } else if (contextValue === 'detail') {
            this.iconPath = new vscode.ThemeIcon('symbol-text');
        } else if (contextValue === 'interactions') {
            this.iconPath = new vscode.ThemeIcon('list-unordered');
        } else if (contextValue === 'interaction') {
            this.iconPath = new vscode.ThemeIcon('debug-step-into');
        }
    }
}

interface TaskInfo {
    traceId: string;
    workerId: string;
    interaction: string;
    startTime: Date;
}

class TasksTreeDataProvider implements vscode.TreeDataProvider<TaskItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<TaskItem | undefined | null | void> = new vscode.EventEmitter<TaskItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<TaskItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private tasks: Map<string, TaskInfo> = new Map();
    
    addTask(traceId: string, workerId: string, interaction: string): void {
        this.tasks.set(traceId, {
            traceId,
            workerId,
            interaction,
            startTime: new Date()
        });
        this._onDidChangeTreeData.fire();
    }
    
    removeTask(traceId: string): void {
        this.tasks.delete(traceId);
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: TaskItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: TaskItem): Thenable<TaskItem[]> {
        if (element) {
            return Promise.resolve([]);
        }
        
        if (this.tasks.size === 0) {
            return Promise.resolve([new TaskItem('(No active tasks)', vscode.TreeItemCollapsibleState.None, true)]);
        }
        
        const items = Array.from(this.tasks.values()).map(task => 
            new TaskItem(
                `${task.interaction} (${task.workerId})`,
                vscode.TreeItemCollapsibleState.None,
                false,
                task.traceId
            )
        );
        
        return Promise.resolve(items);
    }
}

class TaskItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly isEmpty: boolean = false,
        public readonly traceId?: string
    ) {
        super(label, collapsibleState);
        
        if (isEmpty) {
            this.contextValue = 'empty';
            this.iconPath = new vscode.ThemeIcon('info');
        } else {
            this.contextValue = 'task';
            this.iconPath = new vscode.ThemeIcon('sync~spin');
            this.tooltip = `Trace ID: ${traceId}`;
        }
    }
}

async function fetchWorkers(): Promise<WorkerInfo[]> {
    if (!client) {
        return [];
    }
    log('fetchWorkers');
    
    try {
        const result = await client.sendRequest<any>('workspace/executeCommand', {
            command: 'aunic/listWorkers'
        });
        
        log(`fetchWorkers result: ${JSON.stringify(result, null, 2)}`);
        
        if (result && result.workers && Array.isArray(result.workers)) {
            return result.workers;
        }
        return [];
    } catch (error) {
        log(`Failed to fetch workers: ${error}`);
        return [];
    }
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
    outputChannel = vscode.window.createOutputChannel('Aunic LSP Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic LSP Trace');
    
    context.subscriptions.push(outputChannel, traceChannel);
    
    outputChannel.show(true);
    
    workersProvider = new WorkersTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicLspExampleWorkers', {
        treeDataProvider: workersProvider,
        showCollapseAll: true
    });
    context.subscriptions.push(treeView);
    
    tasksProvider = new TasksTreeDataProvider();
    const tasksTreeView = vscode.window.createTreeView('aunicLspExampleTasks', {
        treeDataProvider: tasksProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(tasksTreeView);
    
    const refreshCommand = vscode.commands.registerCommand('aunicLspExample.refreshWorkers', async () => {
        const workers = await fetchWorkers();
        workersProvider.refresh(workers);
        vscode.window.showInformationMessage(`Refreshed workers: ${workers.length} found`);
    });
    context.subscriptions.push(refreshCommand);
    
    log('=== Aunic LSP Example extension is activating ===');
    vscode.window.showInformationMessage('Aunic LSP Example is activating...');
    
    const serverPath = getServerPath();
    
    if (!serverPath) {
        log('ERROR: Server not found');
        vscode.window.showErrorMessage(
            'Aunic LSP Example server not found. Please build it first with: cargo build --example lsp_example'
        );
        return;
    }
    
    log(`Using server at: ${serverPath}`);
    
    const serverOptions: ServerOptions = {
        run: {
            command: serverPath,
            transport: TransportKind.stdio
        },
        debug: {
            command: serverPath,
            transport: TransportKind.stdio,
            options: {
                env: { ...process.env, RUST_LOG: 'debug' }
            }
        }
    };
    
    const middleware: Middleware = {
        sendRequest: async (type, param, token, next) => {
            const method = typeof type === 'string' ? type : type.method;
            log(`>>> SEND REQUEST: ${method}`);
            log(`    params: ${JSON.stringify(param, null, 2)}`);
            
            try {
                const result = await next(type, param, token);
                log(`<<< RESPONSE for ${method}: ${JSON.stringify(result, null, 2)}`);
                return result;
            } catch (error) {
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
                } else {
                    log(`<<< HOVER RESULT: null`);
                }
                return result;
            } catch (error) {
                log(`<<< HOVER ERROR: ${error}`);
                throw error;
            }
        },
    };
    
    const clientOptions: LanguageClientOptions = {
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
    
    client = new LanguageClient(
        'aunicLspExample',
        'Aunic LSP Example',
        serverOptions,
        clientOptions
    );
    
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
        client.onNotification(WorkerStatusChangedNotification, (params: WorkerStatusChangedParams) => {
            log(`Received worker status change: ${JSON.stringify(params)}`);
            
            // Handle different event types
            if (params.TaskStarted) {
                const { trace_id, worker_id, interaction } = params.TaskStarted;
                log(`Task started: ${trace_id} on ${worker_id}`);
                tasksProvider.addTask(trace_id, worker_id, interaction);
            } else if (params.TaskCompleted) {
                const { trace_id } = params.TaskCompleted;
                log(`Task completed: ${trace_id}`);
                tasksProvider.removeTask(trace_id);
            } else if (params.TaskFailed) {
                const { trace_id } = params.TaskFailed;
                log(`Task failed: ${trace_id}`);
                tasksProvider.removeTask(trace_id);
            } else {
                // Refresh workers list for other status changes
                fetchWorkers().then(workers => {
                    workersProvider.refresh(workers);
                });
            }
        });
        
        log('Notification listener registered');
        
        vscode.window.showInformationMessage('Aunic LSP Example started! Hover over any document to see character count.');
    } catch (error) {
        log(`Failed to start client: ${error}`);
        vscode.window.showErrorMessage(`Failed to start Aunic LSP Example: ${error}`);
        client = undefined;
    }
}

export async function deactivate(): Promise<void> {
    if (client) {
        await client.stop();
        client = undefined;
    }
}
