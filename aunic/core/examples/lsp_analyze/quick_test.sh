#!/bin/bash

echo "Testing LSP server logging..."
echo "================================"

# 创建测试输入
cat > /tmp/test_lsp_input.json << 'EOF'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":"file:///tmp","capabilities":{}}}
EOF

echo "Sending initialize request to LSP server..."
echo ""

# 运行LSP服务器并发送请求
cat /tmp/test_lsp_input.json | timeout 2 /home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_analyze_example 2>&1 | head -50

echo ""
echo "================================"
echo "Test complete!"
echo ""
echo "Expected output:"
echo "1. [DEBUG] LSP server starting..."
echo "2. [DEBUG] on_start callback called"
echo "3. [DEBUG] Logger sender set"
echo "4. JSON response from initialize"
