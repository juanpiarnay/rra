#!/usr/bin/env bash
# Let a real agent (Claude Code, headless) port fixture/ to Rust with only the plugin, then check
# the evidence it left. Usage: tests-e2e/agent/run.sh <work dir> [model]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); ROOT=$(cd "$HERE/../.." && pwd)
W=${1:?work dir}; MODEL=${2:-sonnet}
RRA=${RRA:-$ROOT/target/release/rra}
rm -rf "$W"; mkdir -p "$W"
cp -r "$HERE/fixture" "$W/proj"
# The plugin as published, except that it starts this checkout's rra instead of the npm package.
cp -r "$ROOT/plugin" "$W/plugin"
printf '{"mcpServers": {"rra": {"command": "%s", "args": ["mcp"]}}}\n' "$RRA" > "$W/plugin/.mcp.json"
cd "$W/proj"
env -u CLAUDE_CODE_SKIP_PLUGIN_MCP_SERVERS -u CLAUDE_CODE_SKIP_PLUGIN_MCP_SERVERS_EXCEPT \
    -u CLAUDE_CODE_CHILD_SESSION -u CLAUDE_CODE_SESSION_ID -u CLAUDE_CODE_REMOTE_SESSION_ID \
  claude -p "$(cat "$HERE/prompt.md")" --plugin-dir "$W/plugin" --model "$MODEL" --max-turns 150 \
    --permission-mode bypassPermissions --output-format stream-json --verbose > "$W/agent.jsonl" 2> "$W/agent.err" || true
python3 "$HERE/check.py" "$W/proj" "$W/agent.jsonl"
"$RRA" -C "$W/proj" ledger verify
