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
import {
    WorkersTreeDataProvider,
    TasksTreeDataProvider,
    fetchWorkers,
    registerTaskNotifications,
    AunicClient,
} from 'aunic-vscode-common';

interface WorkerStatusChangedParams {
    [key: string]: any;
}

const WorkerStatusChangedNotification = new NotificationType<WorkerStatusChangedParams>('aunic/workerStatusChanged');

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel;
let traceChannel: vscode.OutputChannel;
let workersProvider: WorkersTreeDataProvider;
let tasksProvider: TasksTreeDataProvider;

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

function log(message: string): void {
    const timestamp = new Date().toISOString();
    if (outputChannel) {
        outputChannel.appendLine(`[${timestamp}] ${message}`);
    }
    console.log(message);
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
    
    const refreshCommand = vscode.commands.registerCommand('aunic.refreshWorkers', async () => {
        const workers = await fetchWorkers(client as AunicClient | null);
        workersProvider.refresh(workers);
        vscode.window.showInformationMessage(`Refreshed workers: ${workers.length} found`);
    });
    context.subscriptions.push(refreshCommand);
    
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
                const workers = await fetchWorkers(client as AunicClient | null);
                workersProvider.refresh(workers);
            }, 1000);
        }
    });
    
    try {
        log('Starting client...');
        await client.start();
        log('Client started successfully!');
        
        const taskDisposables = registerTaskNotifications(client as AunicClient, tasksProvider);
        context.subscriptions.push(...taskDisposables);

        client.onNotification(WorkerStatusChangedNotification, (params: WorkerStatusChangedParams) => {
            log(`Received worker status change: ${JSON.stringify(params)}`);
            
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
                fetchWorkers(client as AunicClient | null).then(workers => {
                    workersProvider.refresh(workers);
                });
            }
        });
        
        log('Notification listener registered');
        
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
