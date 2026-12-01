"""Drive `rra mcp` with the official MCP Python SDK: handshake, tool list, and a few real calls.

Usage: python3 mcp_client_check.py <rra binary> <project dir>
"""
import asyncio, json, sys
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

async def main(rra, project):
    params = StdioServerParameters(command=rra, args=["mcp"], cwd=project)
    async with stdio_client(params) as (r, w):
        async with ClientSession(r, w) as s:
            init = await s.initialize()
            print("server:", init.server_info.name, init.server_info.version, "protocol", init.protocol_version)
            assert init.instructions and "rra_capture" in init.instructions
            tools = (await s.list_tools()).tools
            names = [t.name for t in tools]
            print(len(names), "tools:", ", ".join(names))
            assert "rra_approve" not in names
            for t in tools:
                assert t.input_schema["type"] == "object", t.name
            ro = [t.name for t in tools if t.annotations and t.annotations.read_only_hint]
            print("read-only:", ro)
            for name, args in [("rra_init", {}), ("rra_map", {}), ("rra_shim", {"lang": "python", "out": ".rra-shim-test"}),
                               ("rra_status", {}), ("rra_ledger_verify", {}), ("rra_verify", {"suite": "nope", "driver": ["true"]})]:
                res = await s.call_tool(name, args)
                text = res.content[0].text if res.content else ""
                print(f"-- {name} isError={res.is_error}: {text.strip().splitlines()[0][:110] if text.strip() else '(empty)'}")

asyncio.run(main(sys.argv[1], sys.argv[2]))
