//! `rra mcp`: a Model Context Protocol server over stdio (JSON-RPC 2.0, one message per line).
//!
//! Every tool runs the same `rra` subcommand a human would, so agents and humans share one
//! code path and one ledger. The ledger's `actor` is the MCP client's name (e.g. `claude-code`),
//! so the record shows which agent did what.

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::process::Command;

/// MCP revisions this server speaks (it uses tools only, which none of them changed). A client
/// asking for another one gets the latest, as the spec says.
const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Tools that only read: the client may run them without asking.
const READ_ONLY: &[&str] = &["rra_status", "rra_ledger_verify"];

fn tool(name: &str, description: &str, props: &Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": props, "required": required },
        "annotations": {
            "readOnlyHint": READ_ONLY.contains(&name),
            "destructiveHint": false,
            "openWorldHint": false
        }
    })
}

#[allow(clippy::too_many_lines)] // the tool catalogue
fn tools() -> Value {
    let repo = json!({"type": "string", "description": "Path of the repository (contains .rra/). Default: the directory the server was started in (your project)"});
    let driver =
        json!({"type": "array", "items": {"type": "string"}, "description": "Driver command and arguments"});
    let num = json!({"type": "number"});
    json!([
        tool(
            "rra_init",
            "Create .rra/ in a repository.",
            &json!({"repo": repo}),
            &[]
        ),
        tool(
            "rra_map",
            "Parse the repo (tree-sitter): files, functions, imports, the dependency graph, cycles, external packages, porting risks. Returns a summary; the full map is .rra/map.json.",
            &json!({"repo": repo}),
            &[]
        ),
        tool(
            "rra_assess",
            "Verdict per source module (port / keep / defer / skip) with value, risk, effort and reasons. With a profile, also where the time goes. Returns .rra/assessment.md.",
            &json!({"repo": repo, "profile": {"type": "string", "description": "rra shim recording (JSONL) or CSV function,seconds / file,function,seconds"}}),
            &[]
        ),
        tool(
            "rra_assess_submit",
            "Record your own verdicts (they override the heuristic; every verdict needs reasons). Then call rra_assess again.",
            &json!({"repo": repo, "verdicts": {"type": "array", "items": {"type": "object", "properties": {
                "path": {"type": "string"}, "verdict": {"type": "string", "enum": ["port", "keep", "defer", "skip"]},
                "reasons": {"type": "array", "items": {"type": "string"}}}, "required": ["path", "verdict", "reasons"]}}}),
            &["verdicts"]
        ),
        tool(
            "rra_plan",
            "Migration waves from the dependency graph: what each wave must expose to code that stays, calls back into the original, how callers reach Rust. Returns .rra/plan.md.",
            &json!({"repo": repo}),
            &[]
        ),
        tool(
            "rra_port",
            "Write the context pack for one wave (or a module's wave): what to expose, callers, callbacks, risks, sources, generated drivers for the original, steps. Returns CONTEXT.md.",
            &json!({"repo": repo, "wave": {"type": "integer"}, "module": {"type": "string"}}),
            &[]
        ),
        tool(
            "rra_status",
            "List recorded suites and the latest verify/gate result for each, from the ledger.",
            &json!({"repo": repo}),
            &[]
        ),
        tool(
            "rra_capture",
            "Record the ORIGINAL program's behavior: run a JSONL file of calls through its driver.",
            &json!({"repo": repo, "suite": {"type": "string"}, "inputs": {"type": "string", "description": "JSONL file of {id, fn, args}"}, "driver": driver}),
            &["suite", "inputs", "driver"]
        ),
        tool(
            "rra_verify",
            "Replay a recorded suite against the Rust port's driver and report every difference. Mismatches are a result, not a tool error: read them, fix the port (or the driver), run again.",
            &json!({"repo": repo, "suite": {"type": "string"}, "candidate": {"type": "string"}, "driver": driver,
                    "abs": num, "rel": num, "ulps": {"type": "integer"}, "lenient_errors": {"type": "boolean"}, "show": {"type": "integer", "description": "Mismatches to print (default 20)"},
                    "rules": {"type": "string", "description": "TOML file with [[compare]] rules (default: rra.toml if present)"}, "no_rules": {"type": "boolean"}}),
            &["suite", "driver"]
        ),
        tool(
            "rra_fuzz",
            "Grow a suite automatically by mutating recorded calls; with a candidate, hunt for divergences.",
            &json!({"repo": repo, "from": {"type": "string"}, "into": {"type": "string"}, "budget": {"type": "integer"},
                    "seed": {"type": "integer"}, "fns": {"type": "string", "description": "Comma-separated functions to explore even if no seed calls them"}, "keep_types": {"type": "boolean", "description": "Mutate values only within their JSON type (statically typed APIs)"}, "candidate": {"type": "string", "description": "Candidate driver command line"},
                    "keep_per_divergence": {"type": "integer", "description": "With a candidate: examples kept per kind of disagreement (default 3, 0 = all)"},
                    "rules": {"type": "string", "description": "TOML file with [[compare]] rules"}, "no_rules": {"type": "boolean"},
                    "lenient_errors": {"type": "boolean"}, "abs": num, "rel": num, "ulps": {"type": "integer"}, "driver": driver}),
            &["from", "into", "driver"]
        ),
        tool(
            "rra_shrink",
            "Reduce every kind of disagreement in a suite (e.g. the output of rra_fuzz with a candidate) to the simplest call that still shows it, and write one case per bug. Read these first: they show each bug's essence.",
            &json!({"repo": repo, "from": {"type": "string"}, "into": {"type": "string"}, "candidate": {"type": "string", "description": "Candidate driver command line"},
                    "rounds": {"type": "integer", "description": "Most rounds (default 200)"}, "per_kind": {"type": "integer", "description": "Examples shrunk per kind of disagreement (default 1)"},
                    "rules": {"type": "string", "description": "TOML file with [[compare]] rules"}, "no_rules": {"type": "boolean"},
                    "lenient_errors": {"type": "boolean"}, "abs": num, "rel": num, "ulps": {"type": "integer"}, "driver": driver}),
            &["from", "into", "candidate", "driver"]
        ),
        tool(
            "rra_gate",
            "Run every check in rra.toml (parity, crashes, fuzz, unsafe, panics, clippy) and record the verdict.",
            &json!({"repo": repo, "config": {"type": "string"}}),
            &[]
        ),
        tool(
            "rra_promote",
            "Turn divergences logged by a shim in shadow mode into cases of a suite.",
            &json!({"repo": repo, "from": {"type": "string"}, "into": {"type": "string"}}),
            &["from", "into"]
        ),
        tool(
            "rra_profile",
            "Where the time goes in a shim recording of real use: cost per function and what to port first (Amdahl).",
            &json!({"repo": repo, "from": {"type": "string", "description": "Shim recording, e.g. .rra/recordings/semver.jsonl"}, "app_ms": num}),
            &["from"]
        ),
        tool(
            "rra_mutants",
            "Plant plausible bugs in the Rust port one at a time and report which ones the suites miss (survivors = untested behavior). Configured by [mutants] in rra.toml. Slow: several seconds per mutant.",
            &json!({"repo": repo, "max": {"type": "integer", "description": "Operator mutants to sample (rule mutants always run)"},
                    "only": {"type": "string", "description": "`rules`, an operator, or a file/function substring"}}),
            &[]
        ),
        tool(
            "rra_bridge",
            "Generate an in-process binding (Python via PyO3, Node via napi-rs) that exposes the port's call(fn, args) with the driver protocol's answers, for the shims' rust mode without a subprocess.",
            &json!({"repo": repo, "lang": {"type": "string", "enum": ["python", "node"]},
                    "port": {"type": "string", "description": "Path of the port crate, relative to out (or absolute)"},
                    "package": {"type": "string", "description": "Package name of the port crate"},
                    "call": {"type": "string", "description": "Rust expression using `name: &str` and `args: &[Value]`, returning Result<Value, impl Display>"},
                    "module": {"type": "string", "description": "Module name for import / require"},
                    "out": {"type": "string", "description": "Output directory"}}),
            &["lang", "port", "package", "call", "module", "out"]
        ),
        tool(
            "rra_shim",
            "Write rra's shim (js or python) into the project. Wrap the original module with it to record real calls (record), compare the port live (shadow), or route calls to the port with fallback (rust), per function.",
            &json!({"repo": repo, "lang": {"type": "string", "enum": ["js", "python"]}, "out": {"type": "string", "description": "Directory (default: the repo)"}, "force": {"type": "boolean"}}),
            &["lang"]
        ),
        tool(
            "rra_report",
            "Write .rra/report.md and .rra/report.html: gate, parity, fuzzing, mutants, approvals and the ledger timeline. Returns the Markdown.",
            &json!({"repo": repo}),
            &[]
        ),
        tool(
            "rra_ledger_verify",
            "Check that the evidence ledger hasn't been edited (and, with allowed_signers, that signed approvals are valid).",
            &json!({"repo": repo, "allowed_signers": {"type": "string", "description": "ssh allowed_signers file"}}),
            &[]
        ),
    ])
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn push_opt(args: &mut Vec<String>, flag: &str, v: Option<String>) {
    if let Some(v) = v {
        args.push(flag.into());
        args.push(v);
    }
}

fn push_rules(args: &mut Vec<String>, a: &Value) {
    push_opt(args, "--rules", s(a, "rules").map(String::from));
    if a.get("no_rules").and_then(Value::as_bool) == Some(true) {
        args.push("--no-rules".into());
    }
}

fn driver(a: &Value) -> Vec<String> {
    a.get("driver")
        .and_then(Value::as_array)
        .map(|d| d.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}

fn status(repo: &str) -> String {
    let path = std::path::Path::new(repo).join(".rra/ledger.jsonl");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return format!("no ledger at {}", path.display());
    };
    let mut last: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for line in text.lines() {
        let Ok(e) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let step = e["step"].as_str().unwrap_or("");
        let module = e["module"].as_str().unwrap_or("-").to_string();
        let d = &e["data"];
        let summary = match step {
            "capture" => format!("recorded {} calls", d["cases"]),
            "verify" => format!(
                "verify `{}`: {}% ({}/{})",
                d["candidate"].as_str().unwrap_or("?"),
                d["parity_pct"],
                d["matched"],
                d["total"]
            ),
            "gate" => format!(
                "gate: {}",
                if d["pass"].as_bool() == Some(true) {
                    "PASS"
                } else {
                    "FAIL"
                }
            ),
            _ => continue,
        };
        let key = if step == "gate" {
            "(gate)".to_string()
        } else {
            format!("{module} [{step}]")
        };
        last.insert(
            key,
            format!(
                "{summary}  (by {}, {})",
                e["actor"].as_str().unwrap_or("?"),
                e["ts"].as_str().unwrap_or("")
            ),
        );
    }
    if last.is_empty() {
        return "nothing captured, verified or gated yet (see rra_capture)".into();
    }
    last.into_iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[allow(clippy::too_many_lines)] // one arm per tool
fn call_tool(name: &str, a: &Value, actor: &str) -> (String, bool) {
    let repo = s(a, "repo").unwrap_or(".");
    if name == "rra_status" {
        return (status(repo), false);
    }
    // An agent shouldn't have to learn `rra_init` from an error: create .rra/ on first use.
    if !matches!(name, "rra_init" | "rra_status" | "rra_ledger_verify" | "rra_shim")
        && !std::path::Path::new(repo).join(".rra").is_dir()
    {
        let exe = std::env::current_exe().unwrap_or_else(|_| "rra".into());
        let _ = Command::new(exe)
            .args(["-C", ".", "--actor", actor, "init"])
            .current_dir(repo)
            .output();
    }
    // Run inside the repo so relative driver paths mean the same thing as for a human there.
    let mut args: Vec<String> = vec!["-C".into(), ".".into(), "--actor".into(), actor.into()];
    match name {
        "rra_init" => args.push("init".into()),
        "rra_map" => args.push("map".into()),
        "rra_assess" => {
            args.push("assess".into());
            push_opt(&mut args, "--profile", s(a, "profile").map(String::from));
        }
        "rra_assess_submit" => {
            let path = std::env::temp_dir().join(format!("rra-verdicts-{}.json", std::process::id()));
            if std::fs::write(
                &path,
                a.get("verdicts").map(ToString::to_string).unwrap_or_default(),
            )
            .is_err()
            {
                return ("cannot write a temporary file".into(), true);
            }
            args.extend([
                "assess".into(),
                "submit".into(),
                path.to_string_lossy().into_owned(),
            ]);
        }
        "rra_plan" => args.push("plan".into()),
        "rra_port" => {
            args.push("port".into());
            if let Some(m) = s(a, "module") {
                args.push(m.into());
            }
            push_opt(
                &mut args,
                "--wave",
                a.get("wave").and_then(Value::as_u64).map(|n| n.to_string()),
            );
        }
        "rra_ledger_verify" => {
            args.extend(["ledger".into(), "verify".into()]);
            push_opt(
                &mut args,
                "--allowed-signers",
                s(a, "allowed_signers").map(String::from),
            );
        }
        "rra_shim" => {
            args.push("shim".into());
            args.push(s(a, "lang").unwrap_or_default().into());
            push_opt(&mut args, "--out", s(a, "out").map(String::from));
            if a.get("force").and_then(Value::as_bool) == Some(true) {
                args.push("--force".into());
            }
        }
        "rra_bridge" => {
            args.push("bridge".into());
            args.push(s(a, "lang").unwrap_or_default().into());
            for k in ["port", "package", "call", "module", "out"] {
                push_opt(&mut args, &format!("--{k}"), s(a, k).map(String::from));
            }
        }
        "rra_mutants" => {
            args.push("mutants".into());
            push_opt(
                &mut args,
                "--max",
                a.get("max").and_then(Value::as_u64).map(|n| n.to_string()),
            );
            push_opt(&mut args, "--only", s(a, "only").map(String::from));
        }
        "rra_report" => args.push("report".into()),
        "rra_profile" => {
            args.push("profile".into());
            push_opt(&mut args, "--from", s(a, "from").map(String::from));
            push_opt(
                &mut args,
                "--app-ms",
                a.get("app_ms").filter(|v| v.is_number()).map(ToString::to_string),
            );
        }
        "rra_gate" => {
            args.push("gate".into());
            push_opt(&mut args, "--config", s(a, "config").map(String::from));
        }
        "rra_promote" => {
            args.push("promote".into());
            push_opt(&mut args, "--from", s(a, "from").map(String::from));
            push_opt(&mut args, "--into", s(a, "into").map(String::from));
        }
        "rra_capture" => {
            args.push("capture".into());
            push_opt(&mut args, "--suite", s(a, "suite").map(String::from));
            push_opt(&mut args, "--inputs", s(a, "inputs").map(String::from));
            args.push("--".into());
            args.extend(driver(a));
        }
        "rra_verify" => {
            args.push("verify".into());
            push_opt(&mut args, "--suite", s(a, "suite").map(String::from));
            push_opt(&mut args, "--candidate", s(a, "candidate").map(String::from));
            for k in ["abs", "rel", "ulps", "show"] {
                push_opt(
                    &mut args,
                    &format!("--{k}"),
                    a.get(k).filter(|v| v.is_number()).map(ToString::to_string),
                );
            }
            push_rules(&mut args, a);
            args.push("--no-fail".into());
            if a.get("lenient_errors").and_then(Value::as_bool) == Some(true) {
                args.push("--lenient-errors".into());
            }
            args.push("--".into());
            args.extend(driver(a));
        }
        "rra_fuzz" => {
            args.push("fuzz".into());
            push_opt(&mut args, "--from", s(a, "from").map(String::from));
            push_opt(&mut args, "--into", s(a, "into").map(String::from));
            push_opt(
                &mut args,
                "--budget",
                a.get("budget").filter(|v| v.is_number()).map(ToString::to_string),
            );
            push_opt(
                &mut args,
                "--seed",
                a.get("seed").filter(|v| v.is_number()).map(ToString::to_string),
            );
            push_opt(&mut args, "--candidate", s(a, "candidate").map(String::from));
            push_opt(&mut args, "--fns", s(a, "fns").map(String::from));
            if a.get("keep_types") == Some(&Value::Bool(true)) {
                args.push("--keep-types".into());
            }
            if a.get("lenient_errors") == Some(&Value::Bool(true)) {
                args.push("--lenient-errors".into());
            }
            for k in ["keep_per_divergence", "abs", "rel", "ulps"] {
                push_opt(
                    &mut args,
                    &format!("--{}", k.replace('_', "-")),
                    a.get(k).filter(|v| v.is_number()).map(ToString::to_string),
                );
            }
            push_rules(&mut args, a);
            args.push("--".into());
            args.extend(driver(a));
        }
        "rra_shrink" => {
            args.push("shrink".into());
            push_opt(&mut args, "--from", s(a, "from").map(String::from));
            push_opt(&mut args, "--into", s(a, "into").map(String::from));
            push_opt(&mut args, "--candidate", s(a, "candidate").map(String::from));
            if a.get("lenient_errors") == Some(&Value::Bool(true)) {
                args.push("--lenient-errors".into());
            }
            for k in ["rounds", "per_kind", "abs", "rel", "ulps"] {
                push_opt(
                    &mut args,
                    &format!("--{}", k.replace('_', "-")),
                    a.get(k).filter(|v| v.is_number()).map(ToString::to_string),
                );
            }
            push_rules(&mut args, a);
            args.push("--".into());
            args.extend(driver(a));
        }
        _ => return (format!("unknown tool {name}"), true),
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| "rra".into());
    match Command::new(exe).args(&args).current_dir(repo).output() {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
            let err = String::from_utf8_lossy(&o.stderr);
            if !err.trim().is_empty() {
                text.push_str("\n[stderr]\n");
                text.push_str(&err);
            }
            let attach = match name {
                "rra_report" => Some(".rra/report.md".to_string()),
                "rra_assess" => Some(".rra/assessment.md".to_string()),
                "rra_plan" => Some(".rra/plan.md".to_string()),
                "rra_port" => text.lines().find_map(|l| {
                    l.split_once("context pack in ")
                        .map(|(_, d)| format!("{}/CONTEXT.md", d.trim()))
                }),
                _ => None,
            };
            if let (Some(f), true) = (attach, o.status.success()) {
                if let Ok(md) = std::fs::read_to_string(std::path::Path::new(repo).join(f)) {
                    text.push('\n');
                    text.push_str(&md);
                }
            }
            (text, !o.status.success())
        }
        Err(e) => (format!("cannot run rra: {e}"), true),
    }
}

/// Serve MCP on stdin/stdout until EOF.
pub fn serve() -> std::io::Result<()> {
    let stdin = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut actor = std::env::var("RRA_ACTOR").unwrap_or_else(|_| "mcp-client".into());
    for line in stdin.lines() {
        let line = line?;
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        }; // notifications need no reply
        let method = msg["method"].as_str().unwrap_or("");
        let params = &msg["params"];
        let result = match method {
            "initialize" => {
                if let Some(n) = params["clientInfo"]["name"].as_str() {
                    actor = n.to_string();
                }
                let asked = params["protocolVersion"].as_str().unwrap_or_default();
                let v = PROTOCOLS.iter().find(|p| **p == asked).unwrap_or(&PROTOCOLS[0]);
                Ok(json!({
                    "protocolVersion": v,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "rra", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "rra proves a Rust port behaves like the original: it records what the original does (capture) and checks the port against it (verify), then looks for what the recorded calls miss (fuzz with the port as candidate, mutants), and decides (gate). Order: rra_map, rra_assess (rra_assess_submit to disagree, with reasons), rra_plan, rra_port for a wave (writes CONTEXT.md and drivers for the original); write the Rust and a driver for it (JSONL on stdin/stdout: {id, fn, args} -> {id, ok} or {id, error: 'Class: message'}; for HTTP servers use the driver `rra http-driver --base URL`); rra_capture, rra_verify until 100%, rra_fuzz with the port as candidate, rra_shrink on what it found, rra_mutants, rra_gate, rra_report. rra_shim and rra_bridge move real traffic: record it, shadow the port, route calls to it. Never edit .rra/ by hand. Approvals (`rra approve`) are deliberately not available here: a human signs them. Every step is recorded in .rra/ledger.jsonl with your client name as actor."
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let (text, is_error) = call_tool(name, &params["arguments"], &actor);
                Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
            }
            _ => Err(json!({ "code": -32601, "message": format!("method not found: {method}") })),
        };
        let resp = match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
        };
        serde_json::to_writer(&mut out, &resp)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}
