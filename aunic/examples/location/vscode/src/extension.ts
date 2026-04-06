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
let cursorDecorationType: vscode.TextEditorDecorationType;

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
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'location_example'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'location_example'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'examples', 'location_example'),
        ];
        
        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }
    
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/location_example',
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
    
    cursorDecorationType = vscode.window.createTextEditorDecorationType({
        borderWidth: '0 0 2px 0',
        borderColor: 'red',
        borderStyle: 'solid',
    });
    context.subscriptions.push(cursorDecorationType);
    
    workersProvider = new WorkersTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicLspSimpleWorkers', {
        treeDataProvider: workersProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(treeView);
    
    context.subscriptions.push(
        vscode.window.onDidChangeTextEditorSelection((event) => {
            log(`onDidChangeTextEditorSelection triggered`);
            log(`  textEditor: ${event.textEditor ? 'exists' : 'null'}`);
            if (event.textEditor) {
                log(`  document URI: ${event.textEditor.document.uri.toString()}`);
                log(`  document scheme: ${event.textEditor.document.uri.scheme}`);
                log(`  document fileName: ${event.textEditor.document.fileName}`);
                updateCursorDecorations(event.textEditor);
            }
        })
    );
    
    log('Registered onDidChangeTextEditorSelection listener');
    
    if (vscode.window.activeTextEditor) {
        log(`Active text editor exists`);
        log(`  URI: ${vscode.window.activeTextEditor.document.uri.toString()}`);
        log(`  scheme: ${vscode.window.activeTextEditor.document.uri.scheme}`);
        log(`  fileName: ${vscode.window.activeTextEditor.document.fileName}`);
        updateCursorDecorations(vscode.window.activeTextEditor);
    } else {
        log('No active text editor');
    }
    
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
        log(`State names: ${getStateName(event.oldState)} -> ${getStateName(event.newState)}`);
    });
    
    try {
        log('Starting client...');
        log(`Client before start: ${client}`);
        
        await client.start();
        
        log('Client started successfully!');
        log(`Client after start: ${client}`);
        vscode.window.showInformationMessage('Aunic LSP Simple started! Hover to see "42".');
    } catch (error) {
        log(`Failed to start client: ${error}`);
        log(`Error stack: ${error instanceof Error ? error.stack : 'No stack'}`);
        vscode.window.showErrorMessage(`Failed to start Aunic LSP Simple: ${error}`);
        client = undefined;
    }
}

function getStateName(state: number): string {
    switch (state) {
        case 1: return 'Starting';
        case 2: return 'Running';
        case 3: return 'Stopped';
        default: return 'Unknown';
    }
}

function updateCursorDecorations(editor: vscode.TextEditor): void {
    log(`updateCursorDecorations called, client: ${client ? 'exists' : 'null'}`);
    
    if (!client) {
        log('Client is null, returning');
        return;
    }
    
    const document = editor.document;
    
    log(`Document URI: ${document.uri.toString()}, scheme: ${document.uri.scheme}`);
    
    // Only process file URIs
    if (document.uri.scheme !== 'file') {
        log('Not a file URI, clearing decorations');
        clearAllDecorations();
        return;
    }
    
    const position = editor.selection.active;
    log(`Cursor position: line ${position.line}, character ${position.character}`);
    
    const params = {
        uri: document.uri.toString(),
        position: position
    };
    
    log(`Sending cursorPositionChanged request with params: ${JSON.stringify(params)}`);
    
    client.sendRequest('aunic/cursorPositionChanged', params)
        .then((result: any) => {
            log(`Received result: ${JSON.stringify(result)}`);
            if (result && result.word) {
                log(`Highlighting word: ${result.word}`);
                highlightWordInAllEditors(result.word);
            } else {
                log('No word in result, clearing decorations');
                clearAllDecorations();
            }
        })
        .catch((error: any) => {
            log(`Error sending cursorPositionChanged: ${error}`);
            clearAllDecorations();
        });
}

function highlightWordInAllEditors(word: string): void {
    for (const editor of vscode.window.visibleTextEditors) {
        const document = editor.document;
        const decorations: vscode.DecorationOptions[] = [];
        
        const text = document.getText();
        const lines = text.split('\n');
        
        for (let lineIndex = 0; lineIndex < lines.length; lineIndex++) {
            const line = lines[lineIndex];
            let charIndex = 0;
            
            while (charIndex < line.length) {
                const wordStart = line.indexOf(word, charIndex);
                if (wordStart === -1) break;
                
                const wordEnd = wordStart + word.length;
                
                const isWordBoundaryBefore = wordStart === 0 || 
                    !isWordCharacter(line[wordStart - 1]);
                const isWordBoundaryAfter = wordEnd >= line.length || 
                    !isWordCharacter(line[wordEnd]);
                
                if (isWordBoundaryBefore && isWordBoundaryAfter) {
                    const range = new vscode.Range(
                        new vscode.Position(lineIndex, wordStart),
                        new vscode.Position(lineIndex, wordEnd)
                    );
                    
                    decorations.push({
                        range: range,
                        hoverMessage: `Same word: "${word}"`
                    });
                }
                
                charIndex = wordEnd;
            }
        }
        
        editor.setDecorations(cursorDecorationType, decorations);
    }
}

function isWordCharacter(char: string): boolean {
    return /[a-zA-Z0-9_]/.test(char);
}

function clearAllDecorations(): void {
    for (const editor of vscode.window.visibleTextEditors) {
        editor.setDecorations(cursorDecorationType, []);
    }
}

export async function deactivate(): Promise<void> {
    if (client) {
        await client.stop();
        client = undefined;
    }
}