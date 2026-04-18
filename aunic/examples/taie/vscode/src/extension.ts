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

interface WorkerStatusChangedParams {
    [key: string]: any;
}

const WorkerStatusChangedNotification = new NotificationType<WorkerStatusChangedParams>('aunic/workerStatusChanged');

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel;
let traceChannel: vscode.OutputChannel;
let workersProvider: WorkersTreeDataProvider;
let tasksProvider: TasksTreeDataProvider;
let functionsProvider: FunctionsTreeDataProvider;

function getServerPath(): string | null {
    const config = vscode.workspace.getConfiguration('aunic');
    const configPath = config.get<string>('serverPath');
    
    if (configPath && fs.existsSync(configPath)) {
        return configPath;
    }
    
    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;
        
        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'taie_example'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'taie_example'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'examples', 'taie_example'),
        ];
        
        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }
    
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/taie_example',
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
    
    private workers: string[] = [];
    
    refresh(workers: string[]): void {
        this.workers = workers;
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: WorkerItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: WorkerItem): Thenable<WorkerItem[]> {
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
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly isEmpty: boolean = false
    ) {
        super(label, collapsibleState);
        
        if (isEmpty) {
            this.contextValue = 'empty';
            this.iconPath = new vscode.ThemeIcon('info');
        } else {
            this.contextValue = 'worker';
            this.iconPath = new vscode.ThemeIcon('server');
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

interface FunctionCallInfo {
    functionName: string;
    callers: string[];
    callees: string[];
}

class FunctionsTreeDataProvider implements vscode.TreeDataProvider<FunctionItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<FunctionItem | undefined | null | void> = new vscode.EventEmitter<FunctionItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<FunctionItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private functions: string[] = [];
    private expandedFunctions: Map<string, FunctionCallInfo> = new Map();
    
    refresh(functions: string[]): void {
        this.functions = functions;
        this.expandedFunctions.clear();
        this._onDidChangeTreeData.fire();
    }
    
    isExpanded(functionName: string): boolean {
        return this.expandedFunctions.has(functionName);
    }
    
    expandFunction(functionName: string, callInfo: FunctionCallInfo): void {
        this.expandedFunctions.set(functionName, callInfo);
        this._onDidChangeTreeData.fire();
    }
    
    collapseFunction(functionName: string): void {
        this.expandedFunctions.delete(functionName);
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: FunctionItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: FunctionItem): Thenable<FunctionItem[]> {
        if (!element) {
            if (this.functions.length === 0) {
                return Promise.resolve([new FunctionItem('(No functions available)', vscode.TreeItemCollapsibleState.None, true)]);
            }
            
            return Promise.resolve(this.functions.map(f => {
                const isExpanded = this.expandedFunctions.has(f);
                return new FunctionItem(
                    f,
                    isExpanded ? vscode.TreeItemCollapsibleState.Expanded : vscode.TreeItemCollapsibleState.Collapsed,
                    false,
                    f
                );
            }));
        }
        
        if (element.functionName && this.expandedFunctions.has(element.functionName)) {
            const callInfo = this.expandedFunctions.get(element.functionName)!;
            const items: FunctionItem[] = [];
            
            if (callInfo.callers.length > 0) {
                items.push(new FunctionItem('── Callers ──', vscode.TreeItemCollapsibleState.None, true, undefined, 'header'));
                callInfo.callers.forEach(caller => {
                    items.push(new FunctionItem(`  ↑ ${caller}`, vscode.TreeItemCollapsibleState.None, false, caller, 'caller'));
                });
            }
            
            if (callInfo.callees.length > 0) {
                items.push(new FunctionItem('── Callees ──', vscode.TreeItemCollapsibleState.None, true, undefined, 'header'));
                callInfo.callees.forEach(callee => {
                    items.push(new FunctionItem(`  ↓ ${callee}`, vscode.TreeItemCollapsibleState.None, false, callee, 'callee'));
                });
            }
            
            if (items.length === 0) {
                items.push(new FunctionItem('  (No call information)', vscode.TreeItemCollapsibleState.None, true));
            }
            
            return Promise.resolve(items);
        }
        
        return Promise.resolve([]);
    }
}

class FunctionItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly isEmpty: boolean = false,
        public readonly functionName?: string,
        public readonly contextValue?: string
    ) {
        super(label, collapsibleState);
        
        if (isEmpty) {
            this.contextValue = contextValue || 'empty';
            this.iconPath = new vscode.ThemeIcon('info');
        } else if (contextValue === 'header') {
            this.contextValue = 'header';
            this.iconPath = new vscode.ThemeIcon('symbol-keyword');
        } else if (contextValue === 'caller') {
            this.contextValue = 'caller';
            this.iconPath = new vscode.ThemeIcon('arrow-up');
        } else if (contextValue === 'callee') {
            this.contextValue = 'callee';
            this.iconPath = new vscode.ThemeIcon('arrow-down');
        } else {
            this.contextValue = 'function';
            this.iconPath = new vscode.ThemeIcon('symbol-method');
            this.tooltip = `Function: ${functionName}`;
        }
    }
}

async function fetchWorkers(): Promise<string[]> {
    if (!client) {
        return [];
    }
    
    try {
        const result = await client.sendRequest<any>('workspace/executeCommand', {
            command: 'aunic/listWorkers'
        });
        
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
    
    functionsProvider = new FunctionsTreeDataProvider();
    const functionsTreeView = vscode.window.createTreeView('aunicFunctions', {
        treeDataProvider: functionsProvider,
        showCollapseAll: true
    });
    context.subscriptions.push(functionsTreeView);
    
    const refreshCommand = vscode.commands.registerCommand('aunic.refreshWorkers', async () => {
        const workers = await fetchWorkers();
        workersProvider.refresh(workers);
        vscode.window.showInformationMessage(`Refreshed workers: ${workers.length} found`);
    });
    context.subscriptions.push(refreshCommand);

    const setTaieJarPathCommand = vscode.commands.registerCommand('aunic.setTaieJarPath', async () => {
        const jarPath = await vscode.window.showInputBox({
            prompt: 'Enter the path to the JAR file to analyze',
            placeHolder: '/path/to/example.jar'
        });

        if (jarPath) {
            if (!fs.existsSync(jarPath)) {
                vscode.window.showErrorMessage(`JAR file not found: ${jarPath}`);
                return;
            }

            try {
                const result = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/setTaieJarPath',
                    arguments: [{ jarPath }]
                });

                if (result && result.success) {
                    vscode.window.showInformationMessage(result.message);
                } else {
                    vscode.window.showErrorMessage(result?.message || 'Failed to set JAR path');
                }
            } catch (error) {
                vscode.window.showErrorMessage(`Error setting JAR path: ${error}`);
            }
        }
    });
    context.subscriptions.push(setTaieJarPathCommand);

    const setTaieJarPathAutoCommand = vscode.commands.registerCommand('aunic.setTaieJarPathAuto', async () => {
        try {
            const result = await client?.sendRequest<any>('workspace/executeCommand', {
                command: 'aunic/setTaieJarPathAuto',
                arguments: []
            });

            if (result && result.success) {
                vscode.window.showInformationMessage(result.message);
            } else {
                vscode.window.showErrorMessage(result?.message || 'Failed to auto-set JAR path');
            }
        } catch (error) {
            vscode.window.showErrorMessage(`Error auto-setting JAR path: ${error}`);
        }
    });
    context.subscriptions.push(setTaieJarPathAutoCommand);

    const analyzeJarCommand = vscode.commands.registerCommand('aunic.analyzeJar', async () => {
        try {
            const result = await client?.sendRequest<any>('workspace/executeCommand', {
                command: 'aunic/analyzeJar',
                arguments: []
            });

            if (result && result.success) {
                const functions = result.functions || [];
                if (functions.length > 0) {
                    const functionsText = functions.join('\n');
                    const outputChannel = vscode.window.createOutputChannel('TAIE Analysis');
                    outputChannel.appendLine('=== TAIE JAR Analysis Results ===');
                    outputChannel.appendLine(`Found ${functions.length} functions:`);
                    outputChannel.appendLine('');
                    outputChannel.appendLine(functionsText);
                    outputChannel.show();
                    vscode.window.showInformationMessage(`Analyzed JAR successfully. Found ${functions.length} functions.`);
                } else {
                    vscode.window.showInformationMessage('No functions found in the JAR.');
                }
            } else {
                vscode.window.showErrorMessage(result?.message || 'Failed to analyze JAR');
            }
        } catch (error) {
            vscode.window.showErrorMessage(`Error analyzing JAR: ${error}`);
        }
    });
    context.subscriptions.push(analyzeJarCommand);
    
    const analyzeCallGraphCommand = vscode.commands.registerCommand('aunic.analyzeCallGraph', async () => {
        try {
            vscode.window.withProgress({
                location: vscode.ProgressLocation.Notification,
                title: "Fetching all functions...",
                cancellable: false
            }, async (progress) => {
                progress.report({ increment: 0, message: "Listing methods..." });
                
                const functionsResult = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/getAllFunctions',
                    arguments: []
                });
                
                if (functionsResult && functionsResult.success) {
                    const functions = functionsResult.functions || [];
                    functionsProvider.refresh(functions);
                    vscode.window.showInformationMessage(
                        `Found ${functions.length} functions. Click a function to analyze its calls.`
                    );
                } else {
                    vscode.window.showErrorMessage(functionsResult?.message || 'Failed to fetch functions');
                }
            });
        } catch (error) {
            vscode.window.showErrorMessage(`Error fetching functions: ${error}`);
        }
    });
    context.subscriptions.push(analyzeCallGraphCommand);
    
    const functionItemClickCommand = vscode.commands.registerCommand('aunic.functionItemClick', async (item: FunctionItem) => {
        if (!item.functionName || item.isEmpty) {
            return;
        }
        
        if (functionsProvider.isExpanded(item.functionName)) {
            functionsProvider.collapseFunction(item.functionName);
            return;
        }
        
        try {
            vscode.window.withProgress({
                location: vscode.ProgressLocation.Notification,
                title: `Analyzing calls for: ${item.functionName}`,
                cancellable: false
            }, async (progress) => {
                progress.report({ increment: 0, message: "Analyzing method calls..." });
                
                const result = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/analyzeMethodCalls',
                    arguments: [{ methodSignature: item.functionName }]
                });
                
                if (result && result.success) {
                    progress.report({ increment: 50, message: "Updating view..." });
                    
                    const callees = result.callees || [];
                    const callInfo: FunctionCallInfo = {
                        functionName: result.methodSignature,
                        callers: [],
                        callees: callees
                    };
                    
                    functionsProvider.expandFunction(item.functionName!, callInfo);
                    vscode.window.showInformationMessage(
                        `Found ${callees.length} callees for method.`
                    );
                } else {
                    vscode.window.showErrorMessage(result?.message || 'Failed to analyze method calls');
                }
            });
        } catch (error) {
            vscode.window.showErrorMessage(`Error analyzing method calls: ${error}`);
        }
    });
    context.subscriptions.push(functionItemClickCommand);
    
    log('=== Aunic extension is activating ===');
    vscode.window.showInformationMessage('Aunic is activating...');
    
    const serverPath = getServerPath();
    
    if (!serverPath) {
        log('ERROR: Server not found');
        vscode.window.showErrorMessage(
            'Aunic server not found. Please build it first with: pixi run cargo build'
        );
        return;
    }
    
    log(`Using server at: ${serverPath}`);
    
    const serverArgs = process.env['AUNIC_SERVER_ARGS']?.split(' ') || [];
    
    const serverOptions: ServerOptions = {
        run: {
            command: serverPath,
            args: serverArgs,
            transport: TransportKind.stdio
        },
        debug: {
            command: serverPath,
            args: serverArgs,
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
        'aunic',
        'Aunic Language Server',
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
        
        // Auto-set TAIE jar path
        try {
            const autoResult = await client?.sendRequest<any>('workspace/executeCommand', {
                command: 'aunic/setTaieJarPathAuto',
                arguments: []
            });
            if (autoResult && autoResult.success) {
                log(`Auto-set JAR path: ${autoResult.jarPath}`);
            }
        } catch (error) {
            log(`Failed to auto-set JAR path: ${error}`);
        }
        
        vscode.window.showInformationMessage('Aunic started! Hover over any document to see character count.');
    } catch (error) {
        log(`Failed to start client: ${error}`);
        vscode.window.showErrorMessage(`Failed to start Aunic: ${error}`);
        client = undefined;
    }
}

export async function deactivate(): Promise<void> {
    log('Deactivating Aunic...');
    
    if (client) {
        log('Stopping LSP client...');
        await client.stop();
        client = undefined;
    }
    
    log('Aunic deactivated');
}