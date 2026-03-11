"use strict";
var __createBinding = (this && this.__createBinding) || (Object.create ? (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    var desc = Object.getOwnPropertyDescriptor(m, k);
    if (!desc || ("get" in desc ? !m.__esModule : desc.writable || desc.configurable)) {
      desc = { enumerable: true, get: function() { return m[k]; } };
    }
    Object.defineProperty(o, k2, desc);
}) : (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    o[k2] = m[k];
}));
var __setModuleDefault = (this && this.__setModuleDefault) || (Object.create ? (function(o, v) {
    Object.defineProperty(o, "default", { enumerable: true, value: v });
}) : function(o, v) {
    o["default"] = v;
});
var __importStar = (this && this.__importStar) || (function () {
    var ownKeys = function(o) {
        ownKeys = Object.getOwnPropertyNames || function (o) {
            var ar = [];
            for (var k in o) if (Object.prototype.hasOwnProperty.call(o, k)) ar[ar.length] = k;
            return ar;
        };
        return ownKeys(o);
    };
    return function (mod) {
        if (mod && mod.__esModule) return mod;
        var result = {};
        if (mod != null) for (var k = ownKeys(mod), i = 0; i < k.length; i++) if (k[i] !== "default") __createBinding(result, mod, k[i]);
        __setModuleDefault(result, mod);
        return result;
    };
})();
Object.defineProperty(exports, "__esModule", { value: true });
exports.activate = activate;
exports.deactivate = deactivate;
const vscode = __importStar(require("vscode"));
const child_process = __importStar(require("child_process"));
const fs = __importStar(require("fs"));
const path = __importStar(require("path"));
const net = __importStar(require("net"));
// 全局配置
const AUNIC_TCP_PORT_RANGE = { start: 9000, end: 9100 };
const AUNIC_DEFAULT_PORT = 9000;
class TcpLspClient {
    constructor() {
        this.buffer = '';
        this.messageCallback = null;
        this.feedbackCallback = null;
        this.socket = new net.Socket();
    }
    onMessage(callback) {
        this.messageCallback = callback;
    }
    onFeedback(callback) {
        this.feedbackCallback = callback;
    }
    async connect(port) {
        return new Promise((resolve) => {
            this.socket.connect(port, '127.0.0.1', () => {
                console.log(`Connected to Aunic server on port ${port}`);
                resolve(true);
            });
            this.socket.on('error', (err) => {
                console.log(`Failed to connect to port ${port}:`, err.message);
                resolve(false);
            });
            this.socket.on('data', (data) => {
                this.buffer += data.toString();
                this.processBuffer();
            });
            this.socket.on('close', () => {
                console.log('Connection closed');
            });
            // 超时处理
            setTimeout(() => {
                resolve(false);
            }, 1000);
        });
    }
    processBuffer() {
        while (true) {
            const headerEnd = this.buffer.indexOf('\r\n\r\n');
            if (headerEnd === -1)
                break;
            const header = this.buffer.substring(0, headerEnd);
            const contentLengthMatch = header.match(/Content-Length: (\d+)/);
            if (!contentLengthMatch) {
                this.buffer = this.buffer.substring(headerEnd + 4);
                continue;
            }
            const contentLength = parseInt(contentLengthMatch[1]);
            const messageStart = headerEnd + 4;
            const messageEnd = messageStart + contentLength;
            if (this.buffer.length < messageEnd)
                break;
            const content = this.buffer.substring(messageStart, messageEnd);
            this.buffer = this.buffer.substring(messageEnd);
            try {
                const message = JSON.parse(content);
                console.log('Received message:', message);
                // 处理反馈消息
                if (message.method === 'aunic/feedback' && this.feedbackCallback) {
                    console.log('Received feedback message from Aunic:', message);
                    this.feedbackCallback(message);
                }
                else if (this.messageCallback) {
                    this.messageCallback(message);
                }
            }
            catch (e) {
                console.error('Failed to parse message:', e);
            }
        }
    }
    sendMessage(message) {
        return new Promise((resolve, reject) => {
            const content = JSON.stringify(message);
            const header = `Content-Length: ${content.length}\r\n\r\n`;
            const data = header + content;
            this.socket.write(data, (error) => {
                if (error) {
                    reject(error);
                }
                else {
                    resolve();
                }
            });
        });
    }
    close() {
        this.socket.end();
    }
}
class LspClient {
    constructor(serverPath) {
        this.stdout = '';
        this.stderr = '';
        this.initialized = false;
        this.process = child_process.spawn(serverPath, [], {
            stdio: ['pipe', 'pipe', 'pipe'],
            cwd: path.dirname(serverPath)
        });
        if (this.process.stdout) {
            this.process.stdout.on('data', (data) => {
                const output = data.toString();
                this.stdout += output;
                console.log('Server output:', output);
            });
        }
        if (this.process.stderr) {
            this.process.stderr.on('data', (data) => {
                const output = data.toString();
                this.stderr += output;
                console.error('Server error:', output);
            });
        }
        this.process.on('exit', (code) => {
            console.log('Server exited with code:', code);
        });
        this.process.on('error', (error) => {
            console.error('Server error:', error);
        });
    }
    async initialize() {
        var _a, _b;
        if (this.initialized) {
            return;
        }
        const initRequest = {
            jsonrpc: '2.0',
            id: 1,
            method: 'initialize',
            params: {
                processId: process.pid,
                rootUri: ((_b = (_a = vscode.workspace.workspaceFolders) === null || _a === void 0 ? void 0 : _a[0]) === null || _b === void 0 ? void 0 : _b.uri.toString()) || null,
                capabilities: {}
            }
        };
        await this.sendMessage(initRequest);
        this.initialized = true;
    }
    sendMessage(message) {
        return new Promise((resolve, reject) => {
            const content = JSON.stringify(message);
            const header = `Content-Length: ${content.length}\r\n\r\n`;
            const data = header + content;
            if (this.process.stdin) {
                this.process.stdin.write(data, (error) => {
                    if (error) {
                        reject(error);
                        return;
                    }
                    // 等待响应
                    setTimeout(() => {
                        resolve({ stdout: this.stdout, stderr: this.stderr });
                    }, 1000);
                });
            }
            else {
                reject(new Error('stdin is null'));
            }
        });
    }
    close() {
        if (this.process) {
            // 发送exit通知
            const exitNotification = {
                jsonrpc: '2.0',
                method: 'exit'
            };
            this.sendMessage(exitNotification).catch(err => {
                console.error('Error sending exit notification:', err);
            });
            // 等待一下再杀死进程
            setTimeout(() => {
                this.process.kill();
            }, 500);
        }
    }
}
// 全局LSP客户端实例
let globalClient = null;
let globalTcpClient = null;
let detectedPort = null;
// 检测现存的aunic实例
async function detectExistingAunic() {
    for (let port = AUNIC_TCP_PORT_RANGE.start; port <= AUNIC_TCP_PORT_RANGE.end; port++) {
        const client = new TcpLspClient();
        const connected = await client.connect(port);
        if (connected) {
            client.close();
            return port;
        }
    }
    return null;
}
function getServerPath() {
    // 尝试多种可能的服务器路径
    const possiblePaths = [
        path.join(__dirname, '..', '..', 'aunic', 'target', 'debug', 'aunic'),
        path.join(process.cwd(), 'aunic', 'target', 'debug', 'aunic'),
        path.join(__dirname, '..', 'aunic', 'target', 'debug', 'aunic'),
        '/home/zhangchi/auni/auni_pixi/aunic/target/debug/aunic' // 绝对路径
    ];
    for (const pathOption of possiblePaths) {
        console.log('Checking path:', pathOption);
        console.log('Exists:', fs.existsSync(pathOption));
        if (fs.existsSync(pathOption)) {
            return pathOption;
        }
    }
    return null;
}
async function getOrCreateClient() {
    if (globalClient) {
        return globalClient;
    }
    const serverPath = getServerPath();
    if (!serverPath) {
        vscode.window.showErrorMessage('Aunic server not found');
        return null;
    }
    vscode.window.showInformationMessage(`Using Aunic server at: ${serverPath}`);
    vscode.window.showInformationMessage('Starting Aunic server...');
    try {
        globalClient = new LspClient(serverPath);
        await globalClient.initialize();
        vscode.window.showInformationMessage('Aunic server initialized successfully!');
        return globalClient;
    }
    catch (error) {
        vscode.window.showErrorMessage(`Error starting Aunic server: ${error}`);
        console.error('Error starting Aunic server:', error);
        globalClient = null;
        return null;
    }
}
async function getOrCreateTcpClient() {
    var _a, _b;
    if (globalTcpClient) {
        return globalTcpClient;
    }
    // 首先检测现存的aunic实例
    const existingPort = await detectExistingAunic();
    if (existingPort) {
        detectedPort = existingPort;
        vscode.window.showInformationMessage(`检测到现存的Aunic服务器实例，端口: ${existingPort}`);
        const client = new TcpLspClient();
        const connected = await client.connect(existingPort);
        if (connected) {
            // 设置反馈处理
            client.onFeedback((feedback) => {
                console.log('Received feedback from Aunic:', feedback);
                if (feedback.params && feedback.params.message) {
                    vscode.window.showInformationMessage(`Aunic反馈: ${feedback.params.message}`);
                }
            });
            globalTcpClient = client;
            return client;
        }
    }
    // 如果没有找到现存的实例，启动新的TCP服务器
    const serverPath = getServerPath();
    if (!serverPath) {
        vscode.window.showErrorMessage('Aunic server not found');
        return null;
    }
    vscode.window.showInformationMessage(`使用端口 ${AUNIC_DEFAULT_PORT} 启动新的Aunic TCP服务器...`);
    // 启动TCP模式的aunic服务器
    const tcpProcess = child_process.spawn(serverPath, ['--tcp', AUNIC_DEFAULT_PORT.toString()], {
        stdio: ['pipe', 'pipe', 'pipe'],
        cwd: path.dirname(serverPath)
    });
    (_a = tcpProcess.stdout) === null || _a === void 0 ? void 0 : _a.on('data', (data) => {
        console.log('TCP Server stdout:', data.toString());
    });
    (_b = tcpProcess.stderr) === null || _b === void 0 ? void 0 : _b.on('data', (data) => {
        console.error('TCP Server stderr:', data.toString());
    });
    // 等待服务器启动
    await new Promise(resolve => setTimeout(resolve, 1000));
    // 连接到新启动的服务器
    const client = new TcpLspClient();
    const connected = await client.connect(AUNIC_DEFAULT_PORT);
    if (connected) {
        // 设置反馈处理
        client.onFeedback((feedback) => {
            console.log('Received feedback from Aunic:', feedback);
            if (feedback.params && feedback.params.message) {
                vscode.window.showInformationMessage(`Aunic反馈: ${feedback.params.message}`);
            }
        });
        detectedPort = AUNIC_DEFAULT_PORT;
        globalTcpClient = client;
        vscode.window.showInformationMessage(`Aunic TCP服务器已启动，端口: ${AUNIC_DEFAULT_PORT}`);
        return client;
    }
    vscode.window.showErrorMessage('无法连接到Aunic TCP服务器');
    return null;
}
function activate(context) {
    console.log('Aunic VSCode Extension activated!');
    // 注册测试命令
    let disposable = vscode.commands.registerCommand('aunic.testCommand', () => {
        vscode.window.showInformationMessage('Aunic test command executed!');
        console.log('Aunic test command executed!');
    });
    // 注册获取编辑位置命令
    let getEditPositionCommand = vscode.commands.registerCommand('aunic.getEditPosition', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor) {
            vscode.window.showErrorMessage('No active editor!');
            return;
        }
        const position = editor.selection.active;
        const line = position.line;
        const column = position.character;
        const fileName = editor.document.fileName;
        vscode.window.showInformationMessage(`Edit position: ${fileName}:${line + 1}:${column + 1}`);
        console.log(`Edit position: ${fileName}:${line + 1}:${column + 1}`);
        // 获取或创建TCP客户端
        const client = await getOrCreateTcpClient();
        if (!client) {
            return;
        }
        // 发送编辑位置通知
        const editPositionNotification = {
            jsonrpc: '2.0',
            method: 'textDocument/didChange',
            params: {
                textDocument: {
                    uri: vscode.Uri.file(fileName).toString(),
                    version: 1
                },
                contentChanges: [{
                        range: {
                            start: { line, character: column },
                            end: { line, character: column }
                        },
                        text: ''
                    }]
            }
        };
        console.log('Sending edit position notification...');
        try {
            await client.sendMessage(editPositionNotification);
            console.log('Edit position notification sent successfully');
            vscode.window.showInformationMessage(`编辑位置已发送到Aunic服务器 (端口: ${detectedPort})`);
        }
        catch (error) {
            vscode.window.showErrorMessage(`Error sending edit position: ${error}`);
            console.error('Error sending edit position:', error);
        }
    });
    // 注册检测Aunic服务器命令
    let detectAunicCommand = vscode.commands.registerCommand('aunic.detectServer', async () => {
        const port = await detectExistingAunic();
        if (port) {
            detectedPort = port;
            vscode.window.showInformationMessage(`检测到现存的Aunic服务器实例，端口: ${port}`);
        }
        else {
            vscode.window.showInformationMessage('未检测到现存的Aunic服务器实例');
        }
    });
    // 注册测试连接命令
    let testConnectionCommand = vscode.commands.registerCommand('aunic.testConnection', async () => {
        var _a, _b;
        const client = await getOrCreateTcpClient();
        if (!client) {
            vscode.window.showErrorMessage('无法连接到Aunic服务器');
            return;
        }
        // 发送测试消息
        const testMessage = {
            jsonrpc: '2.0',
            id: Date.now(),
            method: 'initialize',
            params: {
                processId: process.pid,
                rootUri: ((_b = (_a = vscode.workspace.workspaceFolders) === null || _a === void 0 ? void 0 : _a[0]) === null || _b === void 0 ? void 0 : _b.uri.toString()) || null,
                capabilities: {}
            }
        };
        console.log('Sending test message to Aunic...');
        vscode.window.showInformationMessage('正在发送测试消息到Aunic服务器...');
        try {
            await client.sendMessage(testMessage);
            console.log('Test message sent successfully');
            vscode.window.showInformationMessage('测试消息已发送，等待Aunic反馈...');
        }
        catch (error) {
            vscode.window.showErrorMessage(`发送测试消息失败: ${error}`);
            console.error('Error sending test message:', error);
        }
    });
    context.subscriptions.push(disposable);
    context.subscriptions.push(getEditPositionCommand);
    context.subscriptions.push(detectAunicCommand);
    context.subscriptions.push(testConnectionCommand);
    // 启动时打印信息
    console.log('Aunic VSCode Extension initialized and ready for debugging!');
    vscode.window.showInformationMessage('Aunic VSCode Extension initialized and ready for debugging!');
}
function deactivate() {
    console.log('Aunic VSCode Extension deactivated!');
    if (globalClient) {
        globalClient.close();
        globalClient = null;
    }
    if (globalTcpClient) {
        globalTcpClient.close();
        globalTcpClient = null;
    }
}
