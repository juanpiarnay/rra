# A real agent, only the plugin

`run.sh` gives Claude Code (headless) the plugin in `../../plugin`, a small Python project
(`fixture/`) and the request in `prompt.md`, nothing else. `check.py` then reads what the agent
left: the ledger (which steps ran, by whom, with what results), the tools it called, whether it
tried to approve its own work, and its final answer.

```bash
cargo build --release
tests-e2e/agent/run.sh /tmp/rra-agent-run sonnet     # ~15 minutes, ~$1.50 of API usage
```

`fixture/textkit.py` is 30 lines with the traps a Rust port usually gets wrong: `//` with negative
numbers and floats, `str.title()`, `str.split()` on Unicode whitespace, `round()` (half to even,
on binary floats), `bool` being an `int`, and integers of any size. `LAST_RUN.md` is the output of
the last run.

`mcp_client_check.py` (one folder up) drives `rra mcp` with the official MCP Python SDK, without
a model.
