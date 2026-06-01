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

interface VariableInfo {
    name: string;
    line: number;
    column: number;
    is_definition: boolean;
    kind: string;
}

interface FunctionSymbolInfo {
    name: string;
    parameters: string[];
    variables: VariableInfo[];
}

interface FileSymbolInfo {
    uri: string;
    functions: FunctionSymbolInfo[];
}

interface FileSymbolsResult {
    files: FileSymbolInfo[];
}

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel;
let traceChannel: vscode.OutputChannel;
let analysisProvider: AnalysisTreeDataProvider;
let symbolsProvider: SymbolsTreeDataProvider;
let crossFileHighlights: vscode.Disposable | undefined;
let statusBarItem: vscode.StatusBarItem;

function getServerPath(): string | null {
    const config = vscode.workspace.getConfiguration('aunicLspAnalyze');
    const configPath = config.get<string>('serverPath');
    
    log(`[getServerPath] Checking config path: ${configPath || 'not set'}`);
    
    if (configPath && fs.existsSync(configPath)) {
        log(`[getServerPath] Found server at config path: ${configPath}`);
        return configPath;
    }
    
    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;
        log(`[getServerPath] Workspace root: ${workspaceRoot}`);
        
        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'lsp_analyze_example'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'lsp_analyze_example'),
            path.join(workspaceRoot, '..', 'aunic', 'target', 'debug', 'examples', 'lsp_analyze_example'),
        ];
        
        for (const p of possiblePaths) {
            log(`[getServerPath] Checking: ${p}, exists: ${fs.existsSync(p)}`);
            if (fs.existsSync(p)) {
                log(`[getServerPath] Found server at: ${p}`);
                return p;
            }
        }
    }
    
    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_analyze_example',
    ];
    
    for (const p of absolutePaths) {
        log(`[getServerPath] Checking absolute path: ${p}, exists: ${fs.existsSync(p)}`);
        if (fs.existsSync(p)) {
            log(`[getServerPath] Found server at: ${p}`);
            return p;
        }
    }
    
    log('[getServerPath] No server path found');
    return null;
}

function log(message: string): void {
    const timestamp = new Date().toISOString();
    if (outputChannel) {
        outputChannel.appendLine(`[${timestamp}] ${message}`);
    }
    console.log(message);
}

async function fetchSymbols(): Promise<FileSymbolInfo[]> {
    if (!client) {
        return [];
    }
    
    try {
        const result = await client.sendRequest<FileSymbolsResult>('workspace/executeCommand', {
            command: 'aunic/getFileSymbols',
            arguments: [{}]
        });
        
        if (result && result.files && Array.isArray(result.files)) {
            return result.files;
        }
        return [];
    } catch (error) {
        log(`Failed to fetch symbols: ${error}`);
        return [];
    }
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

class SymbolsTreeDataProvider implements vscode.TreeDataProvider<SymbolItem> {
    private _onDidChangeTreeData: vscode.EventEmitter<SymbolItem | undefined | null | void> = new vscode.EventEmitter<SymbolItem | undefined | null | void>();
    readonly onDidChangeTreeData: vscode.Event<SymbolItem | undefined | null | void> = this._onDidChangeTreeData.event;
    
    private files: FileSymbolInfo[] = [];
    
    refresh(files: FileSymbolInfo[]): void {
        this.files = files;
        this._onDidChangeTreeData.fire();
    }
    
    getTreeItem(element: SymbolItem): vscode.TreeItem {
        return element;
    }
    
    getChildren(element?: SymbolItem): Thenable<SymbolItem[]> {
        if (!element) {
            if (this.files.length === 0) {
                return Promise.resolve([new SymbolItem('(No files analyzed)', vscode.TreeItemCollapsibleState.None, 'empty', undefined, undefined)]);
            }
            return Promise.resolve(this.files.map(f => {
                const fileName = f.uri.split('/').pop() || f.uri;
                const item = new SymbolItem(fileName, vscode.TreeItemCollapsibleState.Collapsed, 'file', f.uri, undefined);
                item.tooltip = f.uri;
                item.description = `${f.functions.length} functions`;
                return item;
            }));
        }
        
        if (element.contextValue === 'file' && element.fileUri) {
            const file = this.files.find(f => f.uri === element.fileUri);
            if (file) {
                return Promise.resolve(file.functions.map(func => {
                    const item = new SymbolItem(func.name, vscode.TreeItemCollapsibleState.Collapsed, 'function', element.fileUri, func.name);
                    item.description = `(${func.parameters.length} params)`;
                    item.iconPath = new vscode.ThemeIcon('symbol-function');
                    return item;
                }));
            }
        }
        
        if (element.contextValue === 'function' && element.fileUri && element.funcName) {
            const file = this.files.find(f => f.uri === element.fileUri);
            if (file) {
                const func = file.functions.find(f => f.name === element.funcName);
                if (func) {
                    const items: SymbolItem[] = [];
                    
                    if (func.parameters.length > 0) {
                        const paramsItem = new SymbolItem('Parameters', vscode.TreeItemCollapsibleState.Collapsed, 'params', element.fileUri, element.funcName);
                        paramsItem.iconPath = new vscode.ThemeIcon('list-unordered');
                        items.push(paramsItem);
                    }
                    
                    const localVars = func.variables.filter(v => v.kind === 'local');
                    if (localVars.length > 0) {
                        const varsItem = new SymbolItem('Local Variables', vscode.TreeItemCollapsibleState.Collapsed, 'vars', element.fileUri, element.funcName);
                        varsItem.iconPath = new vscode.ThemeIcon('symbol-variable');
                        items.push(varsItem);
                    }
                    
                    return Promise.resolve(items);
                }
            }
        }
        
        if (element.contextValue === 'params' && element.fileUri && element.funcName) {
            const file = this.files.find(f => f.uri === element.fileUri);
            if (file) {
                const func = file.functions.find(f => f.name === element.funcName);
                if (func) {
                    return Promise.resolve(func.parameters.map(p => {
                        const item = new SymbolItem(p, vscode.TreeItemCollapsibleState.None, 'param', element.fileUri, element.funcName);
                        item.iconPath = new vscode.ThemeIcon('symbol-parameter');
                        return item;
                    }));
                }
            }
        }
        
        if (element.contextValue === 'vars' && element.fileUri && element.funcName) {
            const file = this.files.find(f => f.uri === element.fileUri);
            if (file) {
                const func = file.functions.find(f => f.name === element.funcName);
                if (func) {
                    const localVars = func.variables.filter(v => v.kind === 'local');
                    const uniqueVars = new Map<string, VariableInfo>();
                    for (const v of localVars) {
                        if (!uniqueVars.has(v.name)) {
                            uniqueVars.set(v.name, v);
                        }
                    }
                    return Promise.resolve(Array.from(uniqueVars.values()).map(v => {
                        const item = new SymbolItem(v.name, vscode.TreeItemCollapsibleState.None, 'var', element.fileUri, element.funcName);
                        item.iconPath = new vscode.ThemeIcon('symbol-variable');
                        item.description = `line ${v.line}`;
                        return item;
                    }));
                }
            }
        }
        
        return Promise.resolve([]);
    }
}

class SymbolItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly contextValue: string,
        public readonly fileUri?: string,
        public readonly funcName?: string
    ) {
        super(label, collapsibleState);
        
        if (contextValue === 'empty') {
            this.iconPath = new vscode.ThemeIcon('info');
        } else if (contextValue === 'file') {
            this.iconPath = new vscode.ThemeIcon('file-code');
        }
    }
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
    outputChannel = vscode.window.createOutputChannel('Aunic LSP Analyze Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic LSP Analyze Trace');
    
    context.subscriptions.push(outputChannel, traceChannel);
    
    outputChannel.show(true);
    log('=== Aunic LSP Analyze extension activating ===');
    log(`Extension path: ${context.extensionPath}`);
    log(`Workspace folders: ${vscode.workspace.workspaceFolders?.map(f => f.uri.fsPath).join(', ') || 'none'}`);
    
    statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 100);
    statusBarItem.text = '$(sync~spin) Aunic LSP Analyze: Activating...';
    statusBarItem.show();
    context.subscriptions.push(statusBarItem);
    
    analysisProvider = new AnalysisTreeDataProvider();
    const treeView = vscode.window.createTreeView('aunicLspAnalyzeAnalysis', {
        treeDataProvider: analysisProvider,
        showCollapseAll: false
    });
    context.subscriptions.push(treeView);
    log('Registered aunicLspAnalyzeAnalysis TreeView');
    
    symbolsProvider = new SymbolsTreeDataProvider();
    const symbolsTreeView = vscode.window.createTreeView('aunicLspAnalyzeSymbols', {
        treeDataProvider: symbolsProvider,
        showCollapseAll: true
    });
    context.subscriptions.push(symbolsTreeView);
    log('Registered aunicLspAnalyzeSymbols TreeView');
    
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
    
    statusBarItem.text = '$(check) Aunic LSP Analyze: Ready';
    
    context.subscriptions.push(
        vscode.workspace.onDidOpenTextDocument(async (document) => {
            if (document.languageId === 'rust' && document.uri.scheme === 'file') {
                const uri = document.uri.toString();
                log(`Auto-adding Rust file to context: ${uri}`);
                
                try {
                    await client!.sendRequest('workspace/executeCommand', {
                        command: 'aunic/addFileToContext',
                        arguments: [{ uri }]
                    });
                    
                    const symbols = await fetchSymbols();
                    symbolsProvider.refresh(symbols);
                    statusBarItem.text = `$(check) Aunic LSP Analyze: ${symbols.length} files`;
                    log(`Auto-added file, total: ${symbols.length} files`);
                } catch (error) {
                    log(`Error auto-adding file: ${error}`);
                }
            }
        })
    );
    
    if (vscode.window.activeTextEditor?.document.languageId === 'rust') {
        const uri = vscode.window.activeTextEditor.document.uri.toString();
        log(`Active Rust file found, adding to context: ${uri}`);
        
        try {
            await client.sendRequest('workspace/executeCommand', {
                command: 'aunic/addFileToContext',
                arguments: [{ uri }]
            });
            
            const symbols = await fetchSymbols();
            symbolsProvider.refresh(symbols);
            statusBarItem.text = `$(check) Aunic LSP Analyze: ${symbols.length} files`;
        } catch (error) {
            log(`Error adding active file: ${error}`);
        }
    }
    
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
                
                const symbols = await fetchSymbols();
                symbolsProvider.refresh(symbols);
            } catch (error) {
                log(`Error adding file: ${error}`);
                vscode.window.showErrorMessage(`Failed to add file: ${error}`);
            }
        })
    );
    
    context.subscriptions.push(
        vscode.commands.registerCommand('aunicLspAnalyze.refreshSymbols', async () => {
            log('Refreshing symbols...');
            
            try {
                const symbols = await fetchSymbols();
                symbolsProvider.refresh(symbols);
                vscode.window.showInformationMessage(`Refreshed: ${symbols.length} files analyzed`);
                statusBarItem.text = `$(check) Aunic LSP Analyze: ${symbols.length} files`;
                log(`Symbols refreshed: ${JSON.stringify(symbols, null, 2)}`);
            } catch (error) {
                log(`Error refreshing symbols: ${error}`);
                vscode.window.showErrorMessage(`Failed to refresh symbols: ${error}`);
            }
        })
    );
    
    context.subscriptions.push(
        vscode.commands.registerCommand('aunicLspAnalyze.testPanel', async () => {
            log('Testing panel...');
            
            const testSymbols: FileSymbolInfo[] = [
                {
                    uri: 'file:///test/file.rs',
                    functions: [
                        {
                            name: 'main',
                            parameters: ['args'],
                            variables: [
                                { name: 'x', line: 5, column: 8, is_definition: true, kind: 'local' },
                                { name: 'y', line: 6, column: 8, is_definition: true, kind: 'local' }
                            ]
                        },
                        {
                            name: 'helper',
                            parameters: ['input'],
                            variables: []
                        }
                    ]
                }
            ];
            
            symbolsProvider.refresh(testSymbols);
            vscode.window.showInformationMessage('Test panel data loaded! Check "Analyzed Files" in Explorer sidebar.');
            log('Test panel data loaded');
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
