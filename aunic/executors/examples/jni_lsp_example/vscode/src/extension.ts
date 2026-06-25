import * as vscode from 'vscode';
import * as path from 'path';
import * as fs from 'fs';
import {
    LanguageClient,
    LanguageClientOptions,
    ServerOptions,
    TransportKind,
    Middleware,
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;
let outputChannel: vscode.OutputChannel;
let traceChannel: vscode.OutputChannel;
let statusBarItem: vscode.StatusBarItem;

function getServerPath(): string | null {
    const config = vscode.workspace.getConfiguration('aunic-jni');
    const configPath = config.get<string>('serverPath');

    if (configPath && fs.existsSync(configPath)) {
        return configPath;
    }

    const workspaceFolders = vscode.workspace.workspaceFolders;
    if (workspaceFolders) {
        const workspaceRoot = workspaceFolders[0].uri.fsPath;

        const possiblePaths = [
            path.join(workspaceRoot, 'aunic', 'target', 'debug', 'examples', 'jni_lsp_example'),
            path.join(workspaceRoot, 'target', 'debug', 'examples', 'jni_lsp_example'),
        ];

        for (const p of possiblePaths) {
            if (fs.existsSync(p)) {
                return p;
            }
        }
    }

    const absolutePaths = [
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/jni_lsp_example',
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
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
    outputChannel = vscode.window.createOutputChannel('Aunic JNI LSP Debug');
    traceChannel = vscode.window.createOutputChannel('Aunic JNI LSP Trace');
    statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);

    context.subscriptions.push(outputChannel, traceChannel, statusBarItem);

    statusBarItem.text = '$(sync~spin) Aunic JNI LSP: Starting...';
    statusBarItem.show();
    outputChannel.show(true);

    log('=== Aunic JNI LSP extension is activating ===');

    const serverPath = getServerPath();

    if (!serverPath) {
        log('ERROR: Server not found');
        statusBarItem.text = '$(error) Aunic JNI LSP: Server not found';
        vscode.window.showErrorMessage(
            'Aunic JNI LSP server not found. Please build it first with: pixi run cargo build'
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
            try {
                const result = await next(type, param, token);
                log(`<<< RESPONSE for ${method}`);
                return result;
            } catch (error) {
                log(`<<< ERROR for ${method}: ${error}`);
                throw error;
            }
        },

        didOpen: (document, next) => {
            log(`>>> DID OPEN: ${document.uri.toString()}`);
            return next(document);
        },

        didChange: (event, next) => {
            log(`>>> DID CHANGE: ${event.document.uri.toString()}`);
            return next(event);
        },

        provideHover: async (document, position, token, next) => {
            log(`>>> HOVER at ${document.uri.toString()}:${position.line}:${position.character}`);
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
            { scheme: 'file', language: 'java' },
            { scheme: 'file', language: 'c' },
            { scheme: 'file', language: 'cpp' },
        ],
        outputChannel: traceChannel,
        traceOutputChannel: traceChannel,
        middleware: middleware,
    };

    client = new LanguageClient(
        'aunic-jni',
        'Aunic JNI Language Server',
        serverOptions,
        clientOptions
    );

    client.onDidChangeState((event) => {
        log(`Client state changed: ${event.oldState} -> ${event.newState}`);
        if (event.newState === 2) {
            statusBarItem.text = '$(check) Aunic JNI LSP: Connected';
            statusBarItem.tooltip = 'LSP server connected. Hover on symbols in c-src/ or java-src/ to see data flow.';
        } else if (event.newState === 1) {
            statusBarItem.text = '$(sync~spin) Aunic JNI LSP: Connecting...';
        } else {
            statusBarItem.text = '$(circle-slash) Aunic JNI LSP: Stopped';
        }
    });

    try {
        log('Starting client...');
        await client.start();
        log('Client started successfully!');
    } catch (error) {
        log(`Failed to start client: ${error}`);
        statusBarItem.text = '$(error) Aunic JNI LSP: Failed';
        vscode.window.showErrorMessage(`Failed to start Aunic JNI LSP: ${error}`);
        client = undefined;
    }
}

export async function deactivate(): Promise<void> {
    log('Deactivating Aunic JNI LSP...');

    if (client) {
        log('Stopping LSP client...');
        await client.stop();
        client = undefined;
    }

    log('Aunic JNI LSP deactivated');
}
