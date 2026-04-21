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
import {
    WorkersTreeDataProvider,
    fetchWorkers,
    AunicClient,
} from 'aunic-vscode-common';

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
        showCollapseAll: true
    });
    context.subscriptions.push(treeView);
    
    context.subscriptions.push(
        vscode.window.onDidChangeTextEditorSelection((event) => {
            log(`onDidChangeTextEditorSelection triggered`);
            if (event.textEditor) {
                updateCursorDecorations(event.textEditor);
            }
        })
    );
    
    if (vscode.window.activeTextEditor) {
        updateCursorDecorations(vscode.window.activeTextEditor);
    }
    
    log('=== Aunic LSP Simple extension is activating ===');
    vscode.window.showInformationMessage('Aunic LSP Simple is activating...');
    
    const serverPath = getServerPath();
    
    if (!serverPath) {
        log('ERROR: Server not found');
        vscode.window.showErrorMessage(
            'Aunic LSP Simple server not found. Please build it first with: cargo build --example location_example'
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
        vscode.window.showInformationMessage('Aunic LSP Simple started! Hover to see "42".');
    } catch (error) {
        log(`Failed to start client: ${error}`);
        vscode.window.showErrorMessage(`Failed to start Aunic LSP Simple: ${error}`);
        client = undefined;
    }
}

function updateCursorDecorations(editor: vscode.TextEditor): void {
    if (!client) {
        return;
    }
    
    const document = editor.document;
    
    if (document.uri.scheme !== 'file') {
        clearAllDecorations();
        return;
    }
    
    const position = editor.selection.active;
    
    const params = {
        uri: document.uri.toString(),
        position: position
    };
    
    client.sendRequest('aunic/cursorPositionChanged', params)
        .then((result: any) => {
            if (result && result.word) {
                highlightWordInAllEditors(result.word);
            } else {
                clearAllDecorations();
            }
        })
        .catch(() => {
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
