//! `rra report`: what was checked, how, and by whom, from the evidence ledger.
//!
//! The report is built from `.rra/ledger.jsonl` (and the reports it points to: `gate.json`,
//! `mutants.json`). It is rendered as Markdown (for a PR or a README) and as a single
//! self-contained HTML file (no scripts, no external assets). Everything in it can be traced to
//! a ledger entry number.

use rra_core::Step;
use rra_core::ledger::LedgerEntry;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// A block of content.
enum Block {
    Para(String),
    Table(Vec<String>, Vec<Vec<String>>),
    List(Vec<String>),
}

struct Section {
    title: String,
    blocks: Vec<Block>,
}

/// How an approval checked out (computed by the caller, which may shell out to `ssh-keygen`).
pub struct ApprovalStatus {
    /// Ledger entry number of the approval.
    pub seq: u64,
    /// One-line verdict, e.g. `signed, key belongs to ana` or `unsigned`.
    pub status: String,
}

/// Inputs for a report.
pub struct Input<'a> {
    /// Project name (shown in the title).
    pub project: &'a str,
    /// The verified ledger.
    pub entries: &'a [LedgerEntry],
    /// `.rra/` directory (for `mutants.json`).
    pub rra_dir: &'a Path,
    /// Verdicts for approvals.
    pub approvals: Vec<ApprovalStatus>,
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => "—".into(),
        other => other.to_string(),
    }
}

fn num(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}

fn pct(v: &Value) -> String {
    v.as_f64().map_or_else(|| "—".into(), |p| format!("{p:.2}%"))
}

#[allow(clippy::too_many_lines)] // one pass over the ledger, one section each
fn build(inp: &Input<'_>) -> (String, Vec<Section>) {
    let e = inp.entries;
    let mut out = Vec::new();
    let head = e.last();
    let actors: BTreeMap<&str, usize> = e.iter().fold(BTreeMap::new(), |mut m, x| {
        *m.entry(x.actor.as_str()).or_default() += 1;
        m
    });
    let summary = format!(
        "{} ledger entries, chain intact{}. Actors: {}.",
        e.len(),
        head.map(|h| format!(", head `{}` (#{}, {})", &h.hash[..16], h.seq, h.ts))
            .unwrap_or_default(),
        actors
            .iter()
            .map(|(a, n)| format!("{a} ({n})"))
            .collect::<Vec<_>>()
            .join(", ")
    );

    // Gate
    if let Some(g) = e.iter().rev().find(|x| x.step == Step::Gate) {
        let rows = g.data["checks"]
            .as_array()
            .map(|cs| {
                cs.iter()
                    .map(|c| {
                        vec![
                            if c["pass"] == true {
                                "PASS".into()
                            } else {
                                "FAIL".into()
                            },
                            s(&c["name"]),
                            s(&c["detail"]),
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(Section {
            title: format!("Gate: {}", if g.data["pass"] == true { "PASS" } else { "FAIL" }),
            blocks: vec![
                Block::Para(format!(
                    "Latest `rra gate` run, entry #{} ({}, by {}).",
                    g.seq, g.ts, g.actor
                )),
                Block::Table(vec!["result".into(), "check".into(), "detail".into()], rows),
            ],
        });
    }

    // Parity: latest verify per (suite, candidate)
    let mut latest: BTreeMap<(String, String), &LedgerEntry> = BTreeMap::new();
    let mut captures: BTreeMap<String, &LedgerEntry> = BTreeMap::new();
    for x in e {
        match x.step {
            Step::Verify => {
                latest.insert((x.module.clone().unwrap_or_default(), s(&x.data["candidate"])), x);
            }
            Step::Capture => {
                captures.insert(x.module.clone().unwrap_or_default(), x);
            }
            _ => {}
        }
    }
    if !latest.is_empty() {
        let rows = latest
            .iter()
            .map(|((suite, cand), x)| {
                let d = &x.data;
                let rules = d["policy"]["rules"].as_array().map_or(0, Vec::len);
                let tol = &d["policy"]["tolerance"];
                let mut how = Vec::new();
                if d["policy"]["lenient_errors"] == true {
                    how.push("any error matches".to_string());
                }
                for k in ["abs", "rel", "ulps"] {
                    if tol[k].as_f64().is_some_and(|v| v > 0.0) {
                        how.push(format!("{k} {}", s(&tol[k])));
                    }
                }
                if rules > 0 {
                    how.push(format!("{rules} field rules"));
                }
                vec![
                    suite.clone(),
                    cand.clone(),
                    format!("{} / {}", num(&d["matched"]), num(&d["total"])),
                    pct(&d["parity_pct"]),
                    num(&d["exact"]).to_string(),
                    if how.is_empty() {
                        "exact".into()
                    } else {
                        how.join(", ")
                    },
                    format!("#{}", x.seq),
                ]
            })
            .collect();
        out.push(Section {
            title: "Parity".into(),
            blocks: vec![
                Block::Para("Latest `rra verify` per suite and candidate: recorded calls replayed against the candidate, compared with what the original did.".into()),
                Block::Table(
                    ["suite", "candidate", "matched", "parity", "bit-exact", "comparison", "entry"]
                        .map(String::from)
                        .to_vec(),
                    rows,
                ),
            ],
        });
    }

    // Suites
    if !captures.is_empty() {
        let rows = captures
            .iter()
            .map(|(suite, x)| {
                let d = &x.data;
                let kind = d["kind"].as_str().unwrap_or("recorded");
                let from = match kind {
                    "fuzz" => format!(
                        "fuzzed from `{}` (seed {}){}",
                        s(&d["from"]),
                        s(&d["seed"]),
                        if d["candidate"].is_string() {
                            ", differential"
                        } else {
                            ""
                        }
                    ),
                    "mutant-killers" => "calls that killed surviving mutants".into(),
                    "shrink" => format!("simplest call per kind of disagreement in `{}`", s(&d["from"])),
                    _ => format!("driver `{}`", s(&d["driver"])),
                };
                vec![
                    suite.clone(),
                    num(&d["cases"]).to_string(),
                    from,
                    format!(
                        "`{}`",
                        &s(&d["capture_hash"]).chars().take(16).collect::<String>()
                    ),
                    format!("#{}", x.seq),
                ]
            })
            .collect();
        out.push(Section {
            title: "Recorded behavior".into(),
            blocks: vec![Block::Table(
                ["suite", "calls", "source", "hash", "entry"]
                    .map(String::from)
                    .to_vec(),
                rows,
            )],
        });
    }

    // Fuzzing
    let fuzz: Vec<&LedgerEntry> = e
        .iter()
        .filter(|x| x.step == Step::Capture && x.data["kind"] == "fuzz")
        .collect();
    if !fuzz.is_empty() {
        let rows = fuzz
            .iter()
            .map(|x| {
                let r = &x.data["report"];
                vec![
                    x.module.clone().unwrap_or_default(),
                    num(&r["generated"]).to_string(),
                    num(&r["novel"]).to_string(),
                    if x.data["candidate"].is_string() {
                        num(&r["divergent"]).to_string()
                    } else {
                        "—".into()
                    },
                    num(&r["history_dependent"]).to_string(),
                    format!("#{}", x.seq),
                ]
            })
            .collect();
        out.push(Section {
            title: "Fuzzing".into(),
            blocks: vec![Block::Table(
                [
                    "suite",
                    "generated",
                    "new behaviors",
                    "divergences",
                    "hidden-state calls",
                    "entry",
                ]
                .map(String::from)
                .to_vec(),
                rows,
            )],
        });
    }

    // Mutants
    if let Some(m) = e.iter().rev().find(|x| x.step == Step::Mutants) {
        let d = &m.data;
        let mut blocks = vec![Block::Para(format!(
            "Entry #{}: {} mutants tested of {} sites. The suites caught **{}** ({} killed, {} timed out, {} survived). {} of the survivors were then killed by differential fuzzing; {} remain.",
            m.seq,
            num(&d["tested"]),
            num(&d["sites"]),
            pct(&d["suite_score_pct"]),
            num(&d["killed"]),
            num(&d["timeout"]),
            num(&d["survived_suites"]),
            num(&d["killed_by_fuzz"]),
            num(&d["survived"]),
        ))];
        if let Ok(text) = std::fs::read_to_string(inp.rra_dir.join("mutants.json")) {
            if let Ok(r) = serde_json::from_str::<Value>(&text) {
                if let Some(ops) = r["by_operator"].as_object() {
                    blocks.push(Block::Table(
                        ["operator", "killed", "survived", "unviable"]
                            .map(String::from)
                            .to_vec(),
                        ops.iter()
                            .map(|(k, t)| {
                                vec![k.clone(), s(&t["killed"]), s(&t["survived"]), s(&t["unviable"])]
                            })
                            .collect(),
                    ));
                }
                let alive: Vec<String> = r["results"]
                    .as_array()
                    .map(|rs| {
                        rs.iter()
                            .filter(|x| x["status"] == "survived")
                            .map(|x| {
                                format!(
                                    "`{}:{}` `{}` → `{}` in {}",
                                    s(&x["file"]),
                                    s(&x["line"]),
                                    s(&x["original"]),
                                    s(&x["replacement"]),
                                    s(&x["function"])
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !alive.is_empty() {
                    blocks.push(Block::Para(
                        "Still alive (no recorded or fuzzed call notices them: untested behavior, or equivalent mutants):".into(),
                    ));
                    blocks.push(Block::List(alive));
                }
            }
        }
        out.push(Section {
            title: "Mutation testing".into(),
            blocks,
        });
    }

    // Approvals
    let approvals: Vec<&LedgerEntry> = e
        .iter()
        .filter(|x| x.step == Step::Human && x.data["kind"] == "approve")
        .collect();
    out.push(Section {
        title: "Human review".into(),
        blocks: vec![if approvals.is_empty() {
            Block::Para("No approvals recorded (`rra approve`).".into())
        } else {
            Block::List(
                approvals
                    .iter()
                    .map(|x| {
                        let st = inp
                            .approvals
                            .iter()
                            .find(|a| a.seq == x.seq)
                            .map_or("not checked", |a| a.status.as_str());
                        format!(
                            "#{} {} approved `{}` (evidence up to #{}), {}: {}{}",
                            x.seq,
                            s(&x.data["reviewer"]),
                            s(&x.data["scope"]),
                            s(&x.data["head_seq"]),
                            x.ts,
                            st,
                            if x.data["note"].as_str().is_some_and(|n| !n.is_empty()) {
                                format!(". \"{}\"", s(&x.data["note"]))
                            } else {
                                String::new()
                            }
                        )
                    })
                    .collect(),
            )
        }],
    });

    // Timeline
    out.push(Section {
        title: "Ledger".into(),
        blocks: vec![Block::Table(
            ["#", "time", "step", "subject", "actor"]
                .map(String::from)
                .to_vec(),
            e.iter()
                .map(|x| {
                    vec![
                        x.seq.to_string(),
                        x.ts.clone(),
                        serde_json::to_value(x.step)
                            .ok()
                            .and_then(|v| v.as_str().map(String::from))
                            .unwrap_or_default(),
                        x.module.clone().unwrap_or_default(),
                        x.actor.clone(),
                    ]
                })
                .collect(),
        )],
    });
    (summary, out)
}

fn md_cell(c: &str) -> String {
    c.replace('|', "\\|").replace('\n', " ")
}

/// Render as Markdown.
#[must_use]
pub fn markdown(inp: &Input<'_>) -> String {
    let (summary, sections) = build(inp);
    let mut o = format!("# rra report: {}\n\n{summary}\n", inp.project);
    for sec in sections {
        let _ = write!(o, "\n## {}\n\n", sec.title);
        for b in sec.blocks {
            match b {
                Block::Para(p) => {
                    let _ = writeln!(o, "{p}\n");
                }
                Block::List(items) => {
                    for i in items {
                        let _ = writeln!(o, "- {i}");
                    }
                    o.push('\n');
                }
                Block::Table(h, rows) => {
                    let _ = writeln!(
                        o,
                        "| {} |",
                        h.iter().map(|c| md_cell(c)).collect::<Vec<_>>().join(" | ")
                    );
                    let _ = writeln!(o, "|{}|", vec!["---"; h.len()].join("|"));
                    for r in rows {
                        let _ = writeln!(
                            o,
                            "| {} |",
                            r.iter().map(|c| md_cell(c)).collect::<Vec<_>>().join(" | ")
                        );
                    }
                    o.push('\n');
                }
            }
        }
    }
    o
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Inline Markdown subset used in cells: `code` and **bold**.
fn inline(t: &str) -> String {
    let mut out = String::new();
    for (i, part) in esc(t).split('`').enumerate() {
        if i % 2 == 1 {
            let _ = write!(out, "<code>{part}</code>");
        } else {
            for (j, q) in part.split("**").enumerate() {
                if j % 2 == 1 {
                    let _ = write!(out, "<strong>{q}</strong>");
                } else {
                    out.push_str(q);
                }
            }
        }
    }
    out
}

const CSS: &str = r#"
:root{--bg:#fbfbf9;--fg:#1d1d1b;--muted:#6b6b66;--line:#e3e2dc;--card:#fff;--pass:#1f7a44;--fail:#b3261e;--code:#f1f0ea}
@media (prefers-color-scheme:dark){:root{--bg:#161615;--fg:#ecebe6;--muted:#a3a29b;--line:#2f2e2b;--card:#1e1e1c;--pass:#5cc58a;--fail:#ff8a80;--code:#2a2926}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.55 ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif}
main{max-width:1100px;margin:0 auto;padding:32px 16px 64px}h1{font-size:26px;margin:0 0 6px}h2{font-size:18px;margin:36px 0 10px;padding-top:14px;border-top:1px solid var(--line)}
p{margin:8px 0}.muted{color:var(--muted)}code{font:13px ui-monospace,SFMono-Regular,Menlo,monospace;background:var(--code);padding:1px 4px;border-radius:4px;word-break:break-all}
.wrap{overflow-x:auto;border:1px solid var(--line);border-radius:8px;background:var(--card)}table{border-collapse:collapse;width:100%;font-size:13.5px}
th,td{text-align:left;padding:7px 10px;border-bottom:1px solid var(--line);vertical-align:top}th{font-weight:600;color:var(--muted);white-space:nowrap}tr:last-child td{border-bottom:0}
table{min-width:640px}td code{white-space:nowrap;word-break:normal}td.PASS{color:var(--pass);font-weight:700}td.FAIL{color:var(--fail);font-weight:700}ul{padding-left:20px}li{margin:4px 0}
"#;

/// Render as a self-contained HTML page.
#[must_use]
pub fn html(inp: &Input<'_>) -> String {
    let (summary, sections) = build(inp);
    let mut o = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>rra report: {p}</title><style>{CSS}</style></head><body><main><h1>rra report: {p}</h1><p class=\"muted\">{}</p>",
        inline(&summary),
        p = esc(inp.project)
    );
    for sec in sections {
        let _ = write!(o, "<h2>{}</h2>", inline(&sec.title));
        for b in sec.blocks {
            match b {
                Block::Para(p) => {
                    let _ = write!(o, "<p>{}</p>", inline(&p));
                }
                Block::List(items) => {
                    o.push_str("<ul>");
                    for i in items {
                        let _ = write!(o, "<li>{}</li>", inline(&i));
                    }
                    o.push_str("</ul>");
                }
                Block::Table(h, rows) => {
                    o.push_str("<div class=\"wrap\"><table><thead><tr>");
                    for c in &h {
                        let _ = write!(o, "<th>{}</th>", esc(c));
                    }
                    o.push_str("</tr></thead><tbody>");
                    for r in rows {
                        o.push_str("<tr>");
                        for c in r {
                            let class = if c == "PASS" || c == "FAIL" {
                                format!(" class=\"{c}\"")
                            } else {
                                String::new()
                            };
                            let _ = write!(o, "<td{class}>{}</td>", inline(&c));
                        }
                        o.push_str("</tr>");
                    }
                    o.push_str("</tbody></table></div>");
                }
            }
        }
    }
    o.push_str("<p class=\"muted\" style=\"margin-top:40px\">Generated by <code>rra report</code>. Check it with <code>rra ledger verify</code>: every number above comes from a numbered ledger entry.</p></main></body></html>\n");
    o
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use rra_core::Ledger;
    use rra_core::ledger::NewEntry;
    use serde_json::json;

    #[test]
    fn renders_every_section_and_escapes_html() {
        let dir = std::env::temp_dir().join(format!("rra-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ledger.jsonl");
        let mut l = Ledger::open(&path).unwrap();
        let mut add = |step, module: Option<&str>, data| {
            l.append(NewEntry {
                step,
                module: module.map(String::from),
                actor: "claude".into(),
                data,
            })
            .unwrap();
        };
        add(
            Step::Capture,
            Some("lib"),
            json!({"cases": 3, "driver": "node d.js", "capture_hash": "abcdef0123456789abcd"}),
        );
        add(
            Step::Verify,
            Some("lib"),
            json!({"candidate": "rust", "matched": 3, "total": 3, "parity_pct": 100.0, "exact": 3, "policy": {"tolerance": {"abs": 0.0, "rel": 0.0, "ulps": 0}}}),
        );
        add(
            Step::Gate,
            None,
            json!({"pass": true, "checks": [{"name": "parity:lib", "pass": true, "detail": "<3/3>"}]}),
        );
        add(
            Step::Mutants,
            None,
            json!({"tested": 10, "sites": 50, "suite_score_pct": 90.0, "killed": 9, "timeout": 0, "survived_suites": 1, "killed_by_fuzz": 1, "survived": 0}),
        );
        let entries = rra_core::ledger::verify(&path).unwrap();
        let inp = Input {
            project: "demo",
            entries: &entries,
            rra_dir: &dir,
            approvals: vec![],
        };
        let md = markdown(&inp);
        for want in [
            "## Gate: PASS",
            "## Parity",
            "| lib | rust | 3 / 3 | 100.00% |",
            "## Mutation testing",
            "No approvals",
            "## Ledger",
        ] {
            assert!(md.contains(want), "missing {want:?} in\n{md}");
        }
        let h = html(&inp);
        assert!(h.contains("&lt;3/3&gt;") && !h.contains("<3/3>"));
        assert!(h.contains("<td class=\"PASS\">PASS</td>"));
        assert!(!h.contains("<script"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
