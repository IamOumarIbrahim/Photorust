#!/bin/sh
# Expected: the tools/call reply holds "rust got: hello".
set -e
cd "$(dirname "$0")"
rustc -O echo.rs -o echo
"${BLOOD:-$HOME/.local/blood/blood}" build -o server
printf '%s\n' \
 '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' \
 '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
 '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hello"}}}' \
 | ./server > out.jsonl
cat out.jsonl
grep -q 'rust got: hello' out.jsonl && echo PASS
