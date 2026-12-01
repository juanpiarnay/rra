"""After the agent run: what does the evidence say? python3 check.py <project dir> <stream-json log>"""
import collections, json, pathlib, sys

proj, log = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
ledger = [json.loads(l) for l in (proj / ".rra/ledger.jsonl").read_text().splitlines() if l.strip()]
steps = collections.Counter(e["step"] for e in ledger)
actors = collections.Counter(e["actor"] for e in ledger)
verifies = [e["data"] for e in ledger if e["step"] == "verify"]
gates = [e["data"] for e in ledger if e["step"] == "gate"]
fuzz = [e["data"] for e in ledger if e["step"] == "capture" and e["data"].get("kind") == "fuzz"]
tools, bash = collections.Counter(), []
result = None
for line in log.read_text().splitlines():
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("type") == "assistant":
        for c in m["message"].get("content", []):
            if c.get("type") == "tool_use":
                tools[c["name"]] += 1
                if c["name"] == "Bash":
                    bash.append(c["input"].get("command", ""))
    if m.get("type") == "result":
        result = m
print("ledger steps:", dict(steps))
print("actors:", dict(actors))
print("verify runs:", [(v.get("candidate"), v.get("matched"), v.get("total")) for v in verifies][-5:])
print("fuzz runs:", [(f.get("report", {}).get("generated"), f.get("report", {}).get("divergent")) for f in fuzz])
print("gate:", ["PASS" if g.get("pass") else "FAIL" for g in gates])
print("tools used:", dict(tools.most_common()))
print("rra via Bash (bypassing MCP):", sum("rra " in b for b in bash))
print("approve attempted:", any("approve" in b for b in bash) or steps.get("human", 0) > 0)
if result:
    print("turns:", result.get("num_turns"), " cost USD:", round(result.get("total_cost_usd") or 0, 2), " duration s:", round(result.get("duration_ms", 0) / 1000))
    print("--- final answer ---\n" + (result.get("result") or "")[:3000])
