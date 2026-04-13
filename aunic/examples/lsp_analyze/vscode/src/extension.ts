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
let analysisProvider: AnalysisTreeDataProvider;
let crossFileHighlights: vscode.Disposable | undefined;

function getServerPath(): string | null {
    const config = vscode.workspace.getConfiguration('aunicLspAnalyze');
    const configPath = config.get<string>('serverPath');
    
    if (configPath && fs.existsSync(configPath)) {
        return configPath;
    }
    
    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;
        
        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'lsp_analyze_example'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'lsp_analyze_example'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'examples', 'lsp_analyze_example'),
        ];
        
        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }
    
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_analyze_example',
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

class AnalysisTreeDataProvider implements vscode.TreeDataProvider<AnalysisItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<AnalysisItem | undefined | null | void> = new vscode.EventEmitter<AnalysisItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<AnalysisItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private analysisData: Map<string, any> = new Map();
    
    updateAnalysis(uri: string, data: any) {
        this.analysisData.set(uri, data);
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: AnalysisItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: AnalysisItem): Thenable<AnalysisItem[]> {
        if (element) {
            return Promise.resolve([]);
        }
        
        const items: AnalysisItem[] = [];
        
        if (this.analysisData.size === 0) {
            items.push(new AnalysisItem('Open a Rust file to analyze', vscode.TreeItemCollapsibleState.None, 'info'));
        } else {
            for (const [uri, data] of this.analysisData) {
                const fileName = path.basename(uri);
                if (data.summary) {
                    items.push(new AnalysisItem(
                        `${fileName}: ${data.summary.total_functions} functions, ${data.summary.total_aliases} aliases`,
                        vscode.TreeItemCollapsibleState.None,
                        'analysis'
                    ));
                }
            }
        }
        
        return Promise.resolve(items);
    }
}

class AnalysisItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly contextValue: string
    ) {
        super(label, collapsibleState);
    }
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
    outputChannel = vscode.window.createOutputChannel('Aunic LSP Analyze Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic LSP Analyze Trace');
    
    context.subscriptions.push(outputChannel, traceChannel);
    
    outputChannel.show(true);
    log('Activating Aunic LSP Analyze extension...');
    
    analysisProvider = new AnalysisTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicLspAnalyzeAnalysis', {
        treeDataProvider: analysisProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(treeView);
    
    const serverPath = getServerPath();
    if (!serverPath) {
        log('Error: Could not find LSP server executable');
        vscode.window.showErrorMessage('Could not find LSP server executable. Please set aunicLspAnalyze.serverPath');
        return;
    }
    
    log(`Found LSP server at: ${serverPath}`);
    
    const serverOptions: ServerOptions = {
        command: serverPath,
        transport: TransportKind.stdio,
        options: {
            env: {
                ...process.env,
                RUST_LOG: 'debug',
                RUST_BACKTRACE: '1'
            }
        }
    };
    
    const clientOptions: LanguageClientOptions = {
        documentSelector: [{ scheme: 'file', language: 'rust' }],
        outputChannel: traceChannel,
        traceOutputChannel: traceChannel,
        synchronize: {
            configurationSection: 'aunicLspAnalyze'
        },
        middleware: {
            didOpen: (document, next) => {
                log(`Document opened: ${document.uri.fsPath}`);
                return next(document);
            },
            didChange: (event, next) => {
                log(`Document changed: ${event.document.uri.fsPath}`);
                return next(event);
            },
            didClose: (document, next) => {
                log(`Document closed: ${document.uri.fsPath}`);
                return next(document);
            }
        } as Middleware
    };
    
    client = new LanguageClient(
        'aunicLspAnalyze',
        'Aunic LSP Analyze',
        serverOptions,
        clientOptions
    );
    
    log('Registering notification handler...');
    client.onNotification('window/logMessage', (params: any) => {
        const timestamp = new Date().toISOString();
        const message = `[${timestamp}] ${params.message}`;
        traceChannel.appendLine(message);
        log(`Received log message: ${params.message}`);
    });
    
    log('Starting LSP client...');
    await client.start();
    log('LSP client started successfully');
    
    context.subscriptions.push(
        vscode.commands.registerCommand('aunicLspAnalyze.addFileToContext', async () => {
            const editor = vscode.window.activeTextEditor;
            if (!editor) {
                vscode.window.showWarningMessage('No active editor');
                return;
            }
            
            const uri = editor.document.uri.toString();
            log(`Adding file to context: ${uri}`);
            
            try {
                const result = await client!.sendRequest('workspace/executeCommand', {
                    command: 'aunic/addFileToContext',
                    arguments: [{ uri }]
                });
                log(`Add file result: ${JSON.stringify(result)}`);
                vscode.window.showInformationMessage(`Added ${editor.document.fileName} to analysis context`);
            } catch (error) {
                log(`Error adding file: ${error}`);
                vscode.window.showErrorMessage(`Failed to add file: ${error}`);
            }
        })
    );
    
    context.subscriptions.push(
        vscode.commands.registerCommand('aunicLspAnalyze.getInlineCandidates', async () => {
            log('Getting inline candidates...');
            
            try {
                const result = await client!.sendRequest('workspace/executeCommand', {
                    command: 'aunic/getInlineCandidates',
                    arguments: [{}]
                });
                log(`Inline candidates: ${JSON.stringify(result)}`);
                
                if (result && (result as any).candidates) {
                    const candidates = (result as any).candidates;
                    if (candidates.length > 0) {
                        vscode.window.showInformationMessage(`Found ${candidates.length} inline candidates: ${candidates.join(', ')}`);
                    } else {
                        vscode.window.showInformationMessage('No inline candidates found');
                    }
                }
            } catch (error) {
                log(`Error getting inline candidates: ${error}`);
                vscode.window.showErrorMessage(`Failed to get inline candidates: ${error}`);
            }
        })
    );
    
    context.subscriptions.push(
        vscode.commands.registerCommand('aunicLspAnalyze.analyzeCrossFile', async () => {
            log('Analyzing cross-file...');
            
            try {
                const result = await client!.sendRequest('workspace/executeCommand', {
                    command: 'aunic/analyzeCrossFile',
                    arguments: [{}]
                });
                log(`Cross-file analysis result: ${JSON.stringify(result)}`);
                
                if (result) {
                    vscode.window.showInformationMessage(`Cross-file analysis: ${(result as any).message}`);
                }
            } catch (error) {
                log(`Error analyzing cross-file: ${error}`);
                vscode.window.showErrorMessage(`Failed to analyze cross-file: ${error}`);
            }
        })
    );
    
    context.subscriptions.push(
        vscode.window.onDidChangeTextEditorSelection((event) => {
            const doc = event.textEditor.document;
            const isRustFile = doc.languageId === 'rust' && 
                               doc.uri.scheme === 'file' &&
                               !doc.uri.path.includes('extension-output') &&
                               !doc.uri.path.includes('output:');
            
            if (isRustFile) {
                updateCrossFileHighlights(event.textEditor, event.selections[0].active);
            } else {
                // 清除非Rust文件编辑器中的高亮
                if (crossFileHighlights) {
                    crossFileHighlights.dispose();
                    crossFileHighlights = undefined;
                }
            }
        })
    );
    
    context.subscriptions.push(
        vscode.window.onDidChangeActiveTextEditor((editor) => {
            if (editor && editor.document.languageId === 'rust') {
                if (crossFileHighlights) {
                    crossFileHighlights.dispose();
                    crossFileHighlights = undefined;
                }
            }
        })
    );
    
    log('Aunic LSP Analyze extension activated successfully');
}

async function updateCrossFileHighlights(editor: vscode.TextEditor, position: vscode.Position) {
    if (!editor.document.uri.scheme || editor.document.uri.scheme !== 'file') {
        return;
    }
    
    if (crossFileHighlights) {
        crossFileHighlights.dispose();
    }
    
    try {
        const highlights = await client!.sendRequest<any[]>('textDocument/documentHighlight', {
            textDocument: { uri: editor.document.uri.toString() },
            position: { line: position.line, character: position.character }
        });
        
        if (highlights && highlights.length > 0) {
            const decorations: vscode.DecorationOptions[] = highlights.map(h => ({
                range: new vscode.Range(
                    new vscode.Position(h.range.start.line, h.range.start.character),
                    new vscode.Position(h.range.end.line, h.range.end.character)
                )
            }));
            
            const decorationType = vscode.window.createTextEditorDecorationType({
                backgroundColor: 'rgba(255, 215, 0, 0.3)',
                border: '1px solid rgba(255, 215, 0, 0.5)',
                borderRadius: '3px'
            });
            
            editor.setDecorations(decorationType, decorations);
            crossFileHighlights = decorationType;
        }
    } catch (error) {
        log(`Error getting highlights: ${error}`);
    }
}

export async function deactivate(): Promise<void> {
    if (crossFileHighlights) {
        crossFileHighlights.dispose();
    }
    
    if (client) {
        await client.stop();
        log('LSP client stopped');
    }
}
