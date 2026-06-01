#!/bin/bash

echo "Testing LSP server directly..."

# 设置环境变量
export RUST_LOG=debug
export RUST_BACKTRACE=1

# 创建测试输入
cat > /tmp/lsp_test_input.json << 'EOF'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":"file:///tmp","capabilities":{}}}
EOF

echo "Sending initialize request..."
cat /tmp/lsp_test_input.json | /home/zhangchi/auni/auni_pixi/aunic/target/debug/examples/lsp_analyze_example

echo ""
echo "Test complete. Check if there's any output above."
