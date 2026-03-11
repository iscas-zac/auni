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
class LspClient {
    constructor(serverPath) {
        this.stdout = '';
        this.stderr = '';
        this.process = child_process.spawn(serverPath, [], {
            stdio: ['pipe', 'pipe', 'pipe'],
            cwd: path.dirname(serverPath)
        });
        this.process.stdout.on('data', (data) => {
            this.stdout += data.toString();
            console.log('Server output:', data.toString());
        });
        this.process.stderr.on('data', (data) => {
            this.stderr += data.toString();
            console.error('Server error:', data.toString());
        });
        this.process.on('exit', (code) => {
            console.log('Server exited with code:', code);
        });
        this.process.on('error', (error) => {
            console.error('Server error:', error);
        });
    }
    sendMessage(message) {
        return new Promise((resolve, reject) => {
            const content = JSON.stringify(message);
            const header = `Content-Length: ${content.length}\r\n\r\n`;
            const data = header + content;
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
        });
    }
    close() {
        if (this.process) {
            this.process.kill();
        }
    }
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
        // 启动aunic服务器并发送编辑位置
        await sendEditPositionToAunic(fileName, line, column);
    });
    context.subscriptions.push(disposable);
    context.subscriptions.push(getEditPositionCommand);
}
async function sendEditPositionToAunic(fileName, line, column) {
    var _a;
    const serverPath = path.join(__dirname, '..', '..', 'aunic', 'target', 'debug', 'aunic');
    if (!fs.existsSync(serverPath)) {
        vscode.window.showErrorMessage(`Aunic server not found at: ${serverPath}`);
        return;
    }
    vscode.window.showInformationMessage('Starting Aunic server...');
    const client = new LspClient(serverPath);
    try {
        // 发送初始化请求
        const initRequest = {
            jsonrpc: '2.0',
            id: 1,
            method: 'initialize',
            params: {
                processId: process.pid,
                rootUri: (_a = vscode.workspace.rootUri) === null || _a === void 0 ? void 0 : _a.toString(),
                capabilities: {}
            }
        };
        console.log('Sending initialize request...');
        const initResponse = await client.sendMessage(initRequest);
        console.log('Initialize response:', initResponse);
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
        const editResponse = await client.sendMessage(editPositionNotification);
        console.log('Edit position response:', editResponse);
        // 发送shutdown请求
        const shutdownRequest = {
            jsonrpc: '2.0',
            id: 2,
            method: 'shutdown'
        };
        console.log('Sending shutdown request...');
        const shutdownResponse = await client.sendMessage(shutdownRequest);
        console.log('Shutdown response:', shutdownResponse);
        // 发送exit通知
        const exitNotification = {
            jsonrpc: '2.0',
            method: 'exit'
        };
        console.log('Sending exit notification...');
        await client.sendMessage(exitNotification);
        vscode.window.showInformationMessage('Edit position sent to Aunic server successfully!');
    }
    catch (error) {
        vscode.window.showErrorMessage(`Error sending edit position: ${error}`);
        console.error('Error sending edit position:', error);
    }
    finally {
        client.close();
    }
}
function deactivate() { }
