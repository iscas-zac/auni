const net = require('net');
const readline = require('readline');

// 配置
const HOST = '127.0.0.1';
const PORT = 9000; // 默认端口

class LspClient {
    constructor() {
        this.socket = null;
        this.buffer = '';
        this.requestId = 1;
    }

    connect(port = PORT) {
        return new Promise((resolve, reject) => {
            console.log(`连接到 Aunic 服务器 ${HOST}:${port}...`);
            
            this.socket = net.createConnection({ host: HOST, port }, () => {
                console.log('✅ 成功连接到 Aunic 服务器');
                resolve();
            });

            this.socket.on('error', (err) => {
                console.error('❌ 连接失败:', err.message);
                reject(err);
            });

            this.socket.on('data', (data) => {
                this.buffer += data.toString();
                this.processBuffer();
            });

            this.socket.on('close', () => {
                console.log('🔌 连接已关闭');
            });
        });
    }

    processBuffer() {
        console.log('处理缓冲区:', this.buffer.length, '字节');
        
        while (this.buffer.length > 0) {
            // 尝试找到Content-Length头
            const contentLengthIndex = this.buffer.indexOf('Content-Length:');
            
            if (contentLengthIndex === -1) {
                // 没有找到Content-Length头，尝试直接解析所有JSON对象
                try {
                    // 找到所有的JSON对象
                    let pos = 0;
                    while (pos < this.buffer.length) {
                        const openBrace = this.buffer.indexOf('{', pos);
                        if (openBrace === -1) break;
                        
                        // 找到匹配的闭括号
                        let depth = 1;
                        let closeBrace = openBrace + 1;
                        while (closeBrace < this.buffer.length && depth > 0) {
                            if (this.buffer[closeBrace] === '{') depth++;
                            if (this.buffer[closeBrace] === '}') depth--;
                            closeBrace++;
                        }
                        
                        if (depth === 0) {
                            const content = this.buffer.substring(openBrace, closeBrace);
                            const message = JSON.parse(content);
                            this.handleMessage(message);
                            pos = closeBrace;
                        } else {
                            break;
                        }
                    }
                    
                    // 移除已处理的部分
                    this.buffer = this.buffer.substring(pos).trim();
                    if (this.buffer.length === 0) break;
                    
                    // 继续处理剩余部分
                    continue;
                } catch (e) {
                    console.error('❌ 解析JSON失败:', e);
                    break;
                }
            }

            // 找到Content-Length头
            const contentLengthMatch = this.buffer.substring(contentLengthIndex).match(/Content-Length: (\d+)/);
            if (!contentLengthMatch) {
                console.log('未找到Content-Length值，清除缓冲区');
                this.buffer = '';
                break;
            }

            const contentLength = parseInt(contentLengthMatch[1]);
            const headerEnd = this.buffer.indexOf('\r\n\r\n', contentLengthIndex);
            
            if (headerEnd === -1) {
                console.log('未找到头部结束，等待更多数据');
                break;
            }

            const messageStart = headerEnd + 4;
            const messageEnd = messageStart + contentLength;

            if (this.buffer.length < messageEnd) {
                console.log('消息不完整，等待更多数据');
                break;
            }

            const content = this.buffer.substring(messageStart, messageEnd);
            this.buffer = this.buffer.substring(messageEnd);

            try {
                const message = JSON.parse(content);
                this.handleMessage(message);
            } catch (e) {
                console.error('❌ 解析消息失败:', e);
                console.error('原始消息:', content);
            }
        }
    }

    handleMessage(message) {
        console.log('📥 收到消息:');
        console.log(JSON.stringify(message, null, 2));
        console.log('---');

        // 处理反馈消息
        if (message.method === 'aunic/feedback' && message.params) {
            console.log('✅ 收到 Aunic 反馈:');
            console.log(`   消息: ${message.params.message}`);
            if (message.params.type) {
                console.log(`   类型: ${message.params.type}`);
            }
            if (message.params.timestamp) {
                console.log(`   时间: ${new Date(message.params.timestamp).toLocaleString()}`);
            }
            console.log('---');
        }
    }

    sendMessage(message) {
        return new Promise((resolve, reject) => {
            const content = JSON.stringify(message);
            const header = `Content-Length: ${content.length}\r\n\r\n`;
            const data = header + content;

            if (this.socket) {
                console.log('📤 发送消息:');
                console.log(JSON.stringify(message, null, 2));
                console.log('---');
                
                this.socket.write(data, (error) => {
                    if (error) {
                        console.error('❌ 发送消息失败:', error);
                        reject(error);
                    } else {
                        resolve();
                    }
                });
            } else {
                reject(new Error('连接未建立'));
            }
        });
    }

    async sendInitialize() {
        const message = {
            jsonrpc: '2.0',
            id: this.requestId++,
            method: 'initialize',
            params: {
                processId: process.pid,
                rootUri: null,
                capabilities: {}
            }
        };
        await this.sendMessage(message);
    }

    async sendDidChange() {
        const message = {
            jsonrpc: '2.0',
            method: 'textDocument/didChange',
            params: {
                textDocument: {
                    uri: 'file:///test.js',
                    version: 1
                },
                contentChanges: [{
                    range: {
                        start: { line: 10, character: 5 },
                        end: { line: 10, character: 5 }
                    },
                    text: 'test'
                }]
            }
        };
        await this.sendMessage(message);
    }

    async sendPing() {
        const message = {
            jsonrpc: '2.0',
            id: this.requestId++,
            method: 'ping'
        };
        await this.sendMessage(message);
    }

    close() {
        if (this.socket) {
            this.socket.end();
        }
    }
}

async function main() {
    const client = new LspClient();
    
    try {
        // 连接服务器
        await client.connect();
        
        // 发送初始化消息
        console.log('=== 发送初始化消息 ===');
        await client.sendInitialize();
        await new Promise(resolve => setTimeout(resolve, 1000));
        
        // 发送编辑位置消息
        console.log('=== 发送编辑位置消息 ===');
        await client.sendDidChange();
        await new Promise(resolve => setTimeout(resolve, 1000));
        
        // 发送ping消息
        console.log('=== 发送ping消息 ===');
        await client.sendPing();
        await new Promise(resolve => setTimeout(resolve, 2000));
        
        console.log('测试完成，按任意键退出...');
        
        // 等待用户输入后退出
        const rl = readline.createInterface({
            input: process.stdin,
            output: process.stdout
        });
        
        rl.question('按回车退出...', () => {
            client.close();
            rl.close();
        });
        
    } catch (error) {
        console.error('❌ 测试失败:', error);
        client.close();
    }
}

if (require.main === module) {
    main();
}

module.exports = LspClient;
