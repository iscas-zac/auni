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
let unifiedMethodsProvider: UnifiedMethodsTreeDataProvider;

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

interface ToolDescriptor {
    name: string;
    version: string;
    status: string;
    tool_type: string;
    interactions: { name: string; description: string }[];
}

class WorkersTreeDataProvider implements vscode.TreeDataProvider<WorkerItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<WorkerItem | undefined | null | void> = new vscode.EventEmitter<WorkerItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<WorkerItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private workers: ToolDescriptor[] = [];
    
    refresh(workers: ToolDescriptor[]): void {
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
                new WorkerItem(`Type: ${info.tool_type}`, vscode.TreeItemCollapsibleState.None, 'detail'),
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
                    i => new WorkerItem(`${i.name} - ${i.description}`, vscode.TreeItemCollapsibleState.None, 'interaction')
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
        public readonly status?: string,
        public readonly workerInfo?: ToolDescriptor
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

interface MethodNodeInfo {
    name: string;
    source: 'bytecode' | 'source';
    file?: string;
    full_signature?: string;
    has_source_location?: boolean;
}

class UnifiedMethodsTreeDataProvider implements vscode.TreeDataProvider<UnifiedMethodItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<UnifiedMethodItem | undefined | null | void> = new vscode.EventEmitter<UnifiedMethodItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<UnifiedMethodItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private methods: MethodNodeInfo[] = [];
    private methodsByName: Map<string, MethodNodeInfo[]> = new Map();
    private expandedMethods: Map<string, { callers: string[], callees: string[] }> = new Map();
    
    refresh(methods: MethodNodeInfo[]): void {
        this.methods = methods;
        this.methodsByName.clear();
        this.expandedMethods.clear();
        
        for (const method of methods) {
            if (!this.methodsByName.has(method.name)) {
                this.methodsByName.set(method.name, []);
            }
            this.methodsByName.get(method.name)!.push(method);
        }
        
        this._onDidChangeTreeData.fire();
    }
    
    isExpanded(methodName: string): boolean {
        return this.expandedMethods.has(methodName);
    }
    
    expandFunction(methodName: string, callInfo: { callers: string[], callees: string[] }): void {
        this.expandedMethods.set(methodName, callInfo);
        this._onDidChangeTreeData.fire();
    }
    
    collapseFunction(methodName: string): void {
        this.expandedMethods.delete(methodName);
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: UnifiedMethodItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: UnifiedMethodItem): Thenable<UnifiedMethodItem[]> {
        if (!element) {
            if (this.methods.length === 0) {
                return Promise.resolve([new UnifiedMethodItem('(No methods available)', vscode.TreeItemCollapsibleState.None, true)]);
            }
            
            const items: UnifiedMethodItem[] = [];
            for (const [name, methodInfos] of this.methodsByName) {
                const isExpanded = this.expandedMethods.has(name);
                const sourceTypes = methodInfos.map(m => m.source);
                const hasSource = sourceTypes.includes('source');
                const hasBytecode = sourceTypes.includes('bytecode');
                
                let label = name;
                if (hasSource && hasBytecode) {
                    label = `${name} (source+bytecode)`;
                } else if (hasSource) {
                    label = `${name} (source)`;
                } else {
                    label = `${name} (bytecode)`;
                }
                
                items.push(new UnifiedMethodItem(
                    label,
                    isExpanded ? vscode.TreeItemCollapsibleState.Expanded : vscode.TreeItemCollapsibleState.Collapsed,
                    false,
                    name,
                    'method'
                ));
            }
            return Promise.resolve(items);
        }
        
        if (element.methodName && this.expandedMethods.has(element.methodName)) {
            const callInfo = this.expandedMethods.get(element.methodName)!;
            const items: UnifiedMethodItem[] = [];
            
            if (callInfo.callers.length > 0) {
                items.push(new UnifiedMethodItem('── Callers ──', vscode.TreeItemCollapsibleState.None, true, undefined, 'header'));
                callInfo.callers.forEach(caller => {
                    items.push(new UnifiedMethodItem(`  ↑ ${caller}`, vscode.TreeItemCollapsibleState.None, false, caller, 'caller'));
                });
            }
            
            if (callInfo.callees.length > 0) {
                items.push(new UnifiedMethodItem('── Callees ──', vscode.TreeItemCollapsibleState.None, true, undefined, 'header'));
                callInfo.callees.forEach(callee => {
                    items.push(new UnifiedMethodItem(`  ↓ ${callee}`, vscode.TreeItemCollapsibleState.None, false, callee, 'callee'));
                });
            }
            
            if (items.length === 0) {
                items.push(new UnifiedMethodItem('  (No call information)', vscode.TreeItemCollapsibleState.None, true));
            }
            
            return Promise.resolve(items);
        }
        
        return Promise.resolve([]);
    }
}

class UnifiedMethodItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly isEmpty: boolean = false,
        public readonly methodName?: string,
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
            this.contextValue = 'method';
            this.iconPath = new vscode.ThemeIcon('symbol-method');
            this.tooltip = `Method: ${methodName}`;
            this.command = {
                command: 'aunic.methodItemClick',
                title: 'Expand/Collapse Method',
                arguments: [this]
            };
        }
    }
}

async function fetchWorkers(): Promise<ToolDescriptor[]> {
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

interface JavaMethodInfo {
    signature: string;
    full_signature: string;
    package: string;
    file: string;
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
    outputChannel = vscode.window.createOutputChannel('Aunic LSP Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic LSP Trace');
    
    context.subscriptions.push(outputChannel, traceChannel);
    
    outputChannel.show(true);
    
    workersProvider = new WorkersTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicWorkers', {
        treeDataProvider: workersProvider,
        showCollapseAll: true
    });
    context.subscriptions.push(treeView);
    
    tasksProvider = new TasksTreeDataProvider();
    const tasksTreeView = vscode.window.createTreeView('aunicTasks', {
        treeDataProvider: tasksProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(tasksTreeView);
    
    unifiedMethodsProvider = new UnifiedMethodsTreeDataProvider();
    const unifiedMethodsTreeView = vscode.window.createTreeView('aunicFunctions', {
        treeDataProvider: unifiedMethodsProvider,
        showCollapseAll: true
    });
    context.subscriptions.push(unifiedMethodsTreeView);
    
    const refreshCommand = vscode.commands.registerCommand('aunic.refreshWorkers', async () => {
        const workers = await fetchWorkers();
        workersProvider.refresh(workers);
        vscode.window.showInformationMessage(`Refreshed workers: ${workers.length} found`);
    });
    context.subscriptions.push(refreshCommand);

    const analyzeJarCommand = vscode.commands.registerCommand('aunic.analyzeJar', async () => {
        try {
            vscode.window.withProgress({
                location: vscode.ProgressLocation.Notification,
                title: "Analyzing JAR...",
                cancellable: false
            }, async (progress) => {
                progress.report({ increment: 0, message: "Auto-setting JAR path and analyzing..." });
                
                const result = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/analyzeJar',
                    arguments: []
                });

                if (result && result.success) {
                    const functions = result.functions || [];
                    progress.report({ increment: 80, message: "Updating methods view..." });
                    
                    // Use all_methods from the graph if available, otherwise fall back to functions
                    const allMethods = result.all_methods || [];
                    const methodInfos = allMethods.length > 0 
                        ? allMethods.map((m: any) => ({
                            name: m.name,
                            source: m.has_source ? 'source' as const : 'bytecode' as const
                          }))
                        : functions.map((f: string) => ({
                            name: f,
                            source: 'bytecode' as const
                          }));
                    
                    unifiedMethodsProvider.refresh(methodInfos);
                    
                    vscode.window.showInformationMessage(`Analyzed JAR successfully. Found ${functions.length} methods, ${allMethods.length > 0 ? allMethods.length : functions.length} total in graph.`);
                } else {
                    vscode.window.showErrorMessage(result?.message || 'Failed to analyze JAR');
                }
            });
        } catch (error) {
            vscode.window.showErrorMessage(`Error analyzing JAR: ${error}`);
        }
    });
    context.subscriptions.push(analyzeJarCommand);
    
    const analyzeJavaSourcesCommand = vscode.commands.registerCommand('aunic.analyzeJavaSources', async () => {
        try {
            vscode.window.withProgress({
                location: vscode.ProgressLocation.Notification,
                title: "Analyzing Java sources...",
                cancellable: false
            }, async (progress) => {
                progress.report({ increment: 0, message: "Setting source root and analyzing..." });
                
                const result = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/setAndAnalyzeJavaSources',
                    arguments: []
                });
                
                if (result && result.success) {
                    progress.report({ increment: 80, message: "Updating methods view..." });
                    
                    // Use all_methods from the graph if available, otherwise fall back to methods
                    const allMethods = result.result?.all_methods || [];
                    const sourceMethods = result.result?.methods || [];
                    
                    const methodInfos = allMethods.length > 0
                        ? allMethods.map((m: any) => ({
                            name: m.name,
                            source: m.has_source ? 'source' as const : 'bytecode' as const,
                            file: m.has_source ? undefined : undefined,
                            full_signature: m.name
                          }))
                        : sourceMethods.map((m: any) => ({
                            name: m.full_signature || m.original_signature || 'unknown',
                            source: 'source' as const,
                            file: m.file,
                            full_signature: m.full_signature
                          }));
                    
                    unifiedMethodsProvider.refresh(methodInfos);
                    
                    vscode.window.showInformationMessage(
                        `Analyzed ${result.result?.files_analyzed || 0} files, ${result.result?.methods_mapped || 0} methods mapped, ${allMethods.length > 0 ? allMethods.length : sourceMethods.length} total in graph`
                    );
                } else {
                    vscode.window.showErrorMessage(result?.message || 'Failed to analyze Java sources');
                }
            });
        } catch (error) {
            vscode.window.showErrorMessage(`Error analyzing Java sources: ${error}`);
        }
    });
    context.subscriptions.push(analyzeJavaSourcesCommand);
    
    const methodItemClickCommand = vscode.commands.registerCommand('aunic.methodItemClick', async (item: UnifiedMethodItem) => {
        if (!item.methodName || item.isEmpty) {
            return;
        }
        
        if (unifiedMethodsProvider.isExpanded(item.methodName)) {
            unifiedMethodsProvider.collapseFunction(item.methodName);
            return;
        }
        
        try {
            vscode.window.withProgress({
                location: vscode.ProgressLocation.Notification,
                title: `Analyzing calls for: ${item.methodName}`,
                cancellable: false
            }, async (progress) => {
                progress.report({ increment: 0, message: "Analyzing method calls..." });
                
                const result = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/analyzeMethodCalls',
                    arguments: [{ methodSignature: item.methodName }]
                });
                
                if (result && result.success) {
                    progress.report({ increment: 50, message: "Updating view..." });
                    
                    const callees = result.callees || [];
                    const callers = result.callers || [];
                    const callInfo = {
                        callers: callers,
                        callees: callees
                    };
                    
                    unifiedMethodsProvider.expandFunction(item.methodName!, callInfo);
                    vscode.window.showInformationMessage(
                        `Found ${callers.length} callers and ${callees.length} callees for method.`
                    );
                } else {
                    vscode.window.showErrorMessage(result?.message || 'Failed to analyze method calls');
                }
            });
        } catch (error) {
            vscode.window.showErrorMessage(`Error analyzing method calls: ${error}`);
        }
    });
    context.subscriptions.push(methodItemClickCommand);
    
    const inspectNodeCommand = vscode.commands.registerCommand('aunic.inspectNode', async (item: UnifiedMethodItem) => {
        if (!item.methodName || item.isEmpty) {
            return;
        }
        
        try {
            vscode.window.withProgress({
                location: vscode.ProgressLocation.Notification,
                title: `Inspecting node: ${item.methodName}`,
                cancellable: false
            }, async (progress) => {
                progress.report({ increment: 0, message: "Fetching node information..." });
                
                const nodeInfoResult = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/getNodeInfo',
                    arguments: [{ nodeName: item.methodName }]
                });
                
                if (!nodeInfoResult || !nodeInfoResult.success) {
                    vscode.window.showErrorMessage(nodeInfoResult?.message || 'Failed to get node info');
                    return;
                }
                
                progress.report({ increment: 50, message: "Fetching edge information..." });
                
                const edgesResult = await client?.sendRequest<any>('workspace/executeCommand', {
                    command: 'aunic/getNodeEdges',
                    arguments: [{ nodeName: item.methodName }]
                });
                
                const nodeInfo = nodeInfoResult.node;
                const incoming = edgesResult?.incoming || [];
                const outgoing = edgesResult?.outgoing || [];
                
                let content = `# Node Inspection: ${item.methodName}\n\n`;
                content += `## Node Information\n\n`;
                content += `- **Name**: ${nodeInfo.name}\n`;
                content += `- **Type**: ${nodeInfo.node_type}\n`;
                content += `- **Has Source Location**: ${nodeInfo.has_source_location}\n`;
                
                if (nodeInfo.source_location) {
                    content += `- **Source Location**:\n`;
                    content += `  - File ID: ${nodeInfo.source_location.file_id}\n`;
                    content += `  - Start Offset: ${nodeInfo.source_location.start_offset}\n`;
                    content += `  - End Offset: ${nodeInfo.source_location.end_offset}\n`;
                }
                
                content += `\n## Incoming Edges (${incoming.length})\n\n`;
                if (incoming.length > 0) {
                    content += `| From | To | Relation | Confidence |\n`;
                    content += `|------|----|----------|------------|\n`;
                    for (const edge of incoming) {
                        content += `| ${edge.from} | ${edge.to} | ${edge.relation} | ${edge.confidence} |\n`;
                    }
                } else {
                    content += `*(No incoming edges)*\n`;
                }
                
                content += `\n## Outgoing Edges (${outgoing.length})\n\n`;
                if (outgoing.length > 0) {
                    content += `| From | To | Relation | Confidence |\n`;
                    content += `|------|----|----------|------------|\n`;
                    for (const edge of outgoing) {
                        content += `| ${edge.from} | ${edge.to} | ${edge.relation} | ${edge.confidence} |\n`;
                    }
                } else {
                    content += `*(No outgoing edges)*\n`;
                }
                
                const panel = vscode.window.createWebviewPanel(
                    'aunicNodeInspector',
                    `Node Inspector: ${item.methodName}`,
                    vscode.ViewColumn.Two,
                    {
                        enableScripts: true
                    }
                );
                
                const htmlContent = `
                    <!DOCTYPE html>
                    <html>
                    <head>
                        <meta charset="UTF-8">
                        <style>
                            body { font-family: var(--vscode-font-family); padding: 20px; }
                            h1 { color: var(--vscode-foreground); font-size: 1.5em; }
                            h2 { color: var(--vscode-foreground); font-size: 1.2em; margin-top: 20px; }
                            table { border-collapse: collapse; width: 100%; margin-top: 10px; }
                            th, td { border: 1px solid var(--vscode-panel-border); padding: 8px; text-align: left; }
                            th { background-color: var(--vscode-editor-background); font-weight: bold; }
                            tr:nth-child(even) { background-color: var(--vscode-list-hoverBackground); }
                            ul { list-style-type: none; padding-left: 0; }
                            li { padding: 5px 0; }
                            .must { color: #4ec9b0; }
                            .may { color: #dcdcaa; }
                        </style>
                    </head>
                    <body>
                        ${content.replace(/\n/g, '<br>').replace(/\|/g, '|')}
                    </body>
                    </html>
                `;
                
                panel.webview.html = htmlContent;
            });
        } catch (error) {
            vscode.window.showErrorMessage(`Error inspecting node: ${error}`);
        }
    });
    context.subscriptions.push(inspectNodeCommand);
    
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
        
        vscode.window.showInformationMessage('Aunic started! Click "Analyze JAR" or "Analyze Java Sources" to begin.');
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