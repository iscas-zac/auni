import * as vscode from 'vscode';
import * as path from 'path';
import * as fs from 'fs';
import {
    LanguageClient,
    LanguageClientOptions,
    ServerOptions,
    TransportKind,
    Middleware
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel;
let traceChannel: vscode.OutputChannel;
let workersProvider: WorkersTreeDataProvider;

function getServerPath(): string | null {
    const config = vscode.workspace.getConfiguration('aunicLspSimple');
    const configPath = config.get<string>('serverPath');
    
    if (configPath && fs.existsSync(configPath)) {
        return configPath;
    }
    
    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;
        
        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'lsp_without_analysis'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'lsp_without_analysis'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'examples', 'lsp_without_analysis'),
        ];
        
        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }
    
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_without_analysis',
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
    
    getTreeItem(element: WorkerItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: WorkerItem): Thenable<WorkerItem[]> {
        if (element) {
            return Promise.resolve([]);
        }
        return Promise.resolve([new WorkerItem('(No workers - simple mode)', vscode.TreeItemCollapsibleState.None, true)]);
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

export async function activate(context: vscode.ExtensionContext): Promise<void> {
    outputChannel = vscode.window.createOutputChannel('Aunic LSP Simple Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic LSP Simple Trace');
    
    context.subscriptions.push(outputChannel, traceChannel);
    
    outputChannel.show(true);
    
    workersProvider = new WorkersTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicLspSimpleWorkers', {
        treeDataProvider: workersProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(treeView);
    
    log('=== Aunic LSP Simple extension is activating ===');
    vscode.window.showInformationMessage('Aunic LSP Simple is activating...');
    
    const serverPath = getServerPath();
    
    if (!serverPath) {
        log('ERROR: Server not found');
        vscode.window.showErrorMessage(
            'Aunic LSP Simple server not found. Please build it first with: cargo build --example lsp_without_analysis'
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
        'aunicLspSimple',
        'Aunic LSP Simple',
        serverOptions,
        clientOptions
    );
    
    client.onDidChangeState((event) => {
        log(`Client state changed: ${event.oldState} -> ${event.newState}`);
    });
    
    try {
        log('Starting client...');
        await client.start();
        log('Client started successfully!');
        vscode.window.showInformationMessage('Aunic LSP Simple started! Hover to see "42".');
    } catch (error) {
        log(`Failed to start client: ${error}`);
        vscode.window.showErrorMessage(`Failed to start Aunic LSP Simple: ${error}`);
        client = undefined;
    }
}

export async function deactivate(): Promise<void> {
    if (client) {
        await client.stop();
        client = undefined;
    }
}