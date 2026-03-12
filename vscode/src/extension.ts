import * as vscode from 'vscode';
import * as fs from 'fs';
import * as path from 'path';
import {
  type LanguageClientOptions,
  type ServerOptions,
  LanguageClient,
  TransportKind,
} from "vscode-languageclient/node";

// 全局客户端实例
let client: LanguageClient | null = null;

// 获取服务器路径
function getServerPath(): string | null {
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

// 注册所有命令
function registerCommands(context: vscode.ExtensionContext): void {
  // 注册测试命令
  const testCommandDisposable = vscode.commands.registerCommand('aunic.testCommand1', async () => {
    vscode.window.showInformationMessage('Executing Aunic test command...');
  });
  
  // 注册新命令，用于从服务器获取字符串
  const getStringCommandDisposable = vscode.commands.registerCommand('aunic.getString', async () => {
    if (!client) {
      vscode.window.showErrorMessage('Aunic client not initialized');
      return;
    }
    
    try {
      vscode.window.showInformationMessage('Fetching string from Aunic server...');
      // 调用服务器的testCommand命令
      const result = await client.sendRequest<any>('workspace/executeCommand', {
        command: 'aunic.testCommand'
      });
      
      if (result && result.message) {
        vscode.window.showInformationMessage(`Aunic server says: ${result.message}`);
      } else {
        vscode.window.showInformationMessage('Received empty response from Aunic server');
      }
    } catch (error) {
      vscode.window.showErrorMessage(`Error fetching string: ${error}`);
    }
  });
  
  context.subscriptions.push(testCommandDisposable);
  context.subscriptions.push(getStringCommandDisposable);
}

// 设置客户端通知监听
function setupClientNotifications(): void {
  if (!client) {
    return;
  }

  // 监听服务器发送的通知
  client.onNotification('aunic/connected', (message: any) => {
    console.log('Received connected notification:', message);
    if (message.message) {
      vscode.window.showInformationMessage(`Aunic: ${message.message}`);
    }
  });
}

export async function activate(context: vscode.ExtensionContext) {
  console.log('Aunic VSCode Extension activated!');
  
  const serverPath = getServerPath();
  if (!serverPath) {
    vscode.window.showErrorMessage('Aunic server not found');
    return;
  }

  vscode.window.showInformationMessage(`Using Aunic server at: ${serverPath}`);
  
  // 服务器配置
  const serverOptions: ServerOptions = {
    run: {
      command: serverPath,
      transport: TransportKind.stdio
    },
    debug: {
      command: serverPath,
      transport: TransportKind.stdio,
      options: {
        env: {
          ...process.env,
          RUST_BACKTRACE: '1'
        }
      }
    }
  };

  // 客户端配置
  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      {
        scheme: 'file',
        language: 'java' // 可以根据需要添加其他语言
      }
    ],
    outputChannelName: 'Aunic Language Server',
    synchronize: {
      fileEvents: []
    }
  };

  // 创建语言客户端
  client = new LanguageClient(
    'aunic',
    'Aunic Language Server',
    serverOptions,
    clientOptions
  );

  // 设置通知监听
  setupClientNotifications();
  
  // 注册命令
  registerCommands(context);

  // 启动客户端
  await client.start();
  
  // 启动时打印信息
  console.log('Aunic VSCode Extension initialized and ready!');
  vscode.window.showInformationMessage('Aunic VSCode Extension initialized and ready!');
}

export function deactivate() {
  console.log('Aunic VSCode Extension deactivated!');
  if (!client) {
    return undefined;
  }
  return client.stop();
}
