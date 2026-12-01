//! `rra plan` and `rra port`: in what order to move modules to Rust, what each step must expose
//! to the code that stays, and everything an agent needs to do one step.
//!
//! - **Waves** come from the dependency graph: a module is ported after the modules it depends
//!   on, and a dependency cycle moves as one unit. Wave 1 is the leaves.
//! - **The API of a wave** is every function and type of its modules that code still in the
//!   original language uses after the wave. That is exactly what has to cross the boundary, and
//!   exactly the functions to record with `rra capture` before porting.
//! - **Callbacks** are calls from a ported module back into a module that stays: the expensive
//!   kind of boundary. The plan lists them so they can be designed away (pass data, port the
//!   dependency too, or keep the caller).
//! - **The mechanism** follows the language of the callers: an in-process bridge for Python
//!   and Node (`rra bridge`), the driver protocol (a process) for the rest.

use rra_assess::{Assessment, Verdict};
use rra_map::{FileKind, RepoMap};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

/// A call from a ported module back into code that stays.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Callback {
    /// Ported module.
    pub from: String,
    /// Module that stays.
    pub to: String,
    /// What it uses there.
    pub uses: Vec<String>,
}

/// One step of the migration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Wave {
    /// 1-based.
    pub index: usize,
    /// Modules ported in this wave.
    pub modules: Vec<String>,
    /// Lines of code.
    pub code_lines: usize,
    /// Per module: functions and types that code still in the original uses after this wave.
    pub api: BTreeMap<String, Vec<String>>,
    /// Modules still in the original that call into this wave.
    pub callers: Vec<String>,
    /// Calls from this wave back into modules that stay.
    pub callbacks: Vec<Callback>,
    /// How the callers reach the Rust code.
    pub mechanism: String,
    /// Tests whose calls should be recorded for this wave.
    pub record_from: Vec<String>,
    /// Numeric kernels in this wave.
    pub kernels: Vec<String>,
    /// Suite name to use for this wave's recorded behavior.
    pub suite: String,
}

/// The output of `rra plan` (`.rra/plan.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    /// Schema version.
    pub schema: u32,
    /// Waves in order.
    pub waves: Vec<Wave>,
    /// Lines of code ported by the plan.
    pub ported_lines: usize,
    /// Lines of code that stay (keep + defer).
    pub staying_lines: usize,
    /// After the last wave: dependencies from code that stays into Rust (each one crosses the
    /// boundary at run time).
    pub final_boundary: Vec<Callback>,
    /// Modules waiting for a decision.
    pub deferred: Vec<String>,
}

fn mechanism(map: &RepoMap, callers: &[String]) -> String {
    if callers.is_empty() {
        return "nothing in the original calls it after this wave: wire it in from the Rust side, or it becomes part of the Rust program".into();
    }
    let mut langs: BTreeSet<String> = BTreeSet::new();
    for c in callers {
        if let Some(f) = map.file(c) {
            langs.insert(format!("{:?}", f.language).to_lowercase());
        }
    }
    let parts: Vec<String> = langs
        .iter()
        .map(|l| match l.as_str() {
            "python" => "Python callers: in process with `rra bridge python` (PyO3), behind the shim's record/shadow/rust modes".into(),
            "javascript" | "typescript" => "Node callers: in process with `rra bridge node` (napi-rs), behind the shim".into(),
            other => format!("{other} callers: the driver protocol (a Rust process), or a C ABI via cbindgen for hot paths"),
        })
        .collect();
    parts.join("; ")
}

/// Order the modules assessed as `port` into waves.
#[must_use]
#[allow(clippy::too_many_lines)] // one pass per concern, in order
pub fn plan(map: &RepoMap, a: &Assessment) -> Plan {
    let verdict: HashMap<&str, Verdict> = a.modules.iter().map(|m| (m.path.as_str(), m.verdict)).collect();
    let port: HashSet<&str> = verdict
        .iter()
        .filter(|(_, v)| **v == Verdict::Port)
        .map(|(p, _)| *p)
        .collect();
    let stays: HashSet<&str> = verdict
        .iter()
        .filter(|(_, v)| matches!(v, Verdict::Keep | Verdict::Defer))
        .map(|(p, _)| *p)
        .collect();
    let lines: HashMap<&str, usize> = a
        .modules
        .iter()
        .map(|m| (m.path.as_str(), m.code_lines))
        .collect();
    let kernels: HashMap<&str, &Vec<String>> =
        a.modules.iter().map(|m| (m.path.as_str(), &m.kernels)).collect();

    // Group ported modules by dependency component; deps of a component are components too.
    let comp = |p: &str| map.modules.get(p).map_or(usize::MAX, |m| m.scc);
    let mut members: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for p in &port {
        members.entry(comp(p)).or_default().push((*p).to_string());
    }
    let mut deps: HashMap<usize, HashSet<usize>> = HashMap::new();
    for e in &map.edges {
        if port.contains(e.from.as_str()) && port.contains(e.to.as_str()) {
            let (a, b) = (comp(&e.from), comp(&e.to));
            if a != b {
                deps.entry(a).or_default().insert(b);
            }
        }
    }
    // Wave = 1 + deepest ported dependency. Components ids follow tarjan order (deps first),
    // but compute it as a fixed point to not depend on that.
    let mut wave: HashMap<usize, usize> = members.keys().map(|c| (*c, 1)).collect();
    let mut changed = true;
    let mut guard = 0;
    while changed && guard < members.len() + 2 {
        changed = false;
        guard += 1;
        for c in members.keys() {
            let w = deps.get(c).map_or(1, |ds| {
                ds.iter()
                    .map(|d| wave.get(d).copied().unwrap_or(1) + 1)
                    .max()
                    .unwrap_or(1)
            });
            if w > wave[c] {
                wave.insert(*c, w);
                changed = true;
            }
        }
    }
    let max_wave = wave.values().copied().max().unwrap_or(0);
    let mut by_wave: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (c, ms) in &members {
        by_wave.entry(wave[c]).or_default().extend(ms.iter().cloned());
    }

    let mut done: HashSet<String> = HashSet::new();
    let mut waves = Vec::new();
    for (i, (w, mut mods)) in by_wave.into_iter().enumerate() {
        debug_assert!(w <= max_wave);
        mods.sort();
        for m in &mods {
            done.insert(m.clone());
        }
        let in_wave: HashSet<&str> = mods.iter().map(String::as_str).collect();
        let mut api: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut callers: BTreeSet<String> = BTreeSet::new();
        let mut callbacks = Vec::new();
        for e in &map.edges {
            let into = in_wave.contains(e.to.as_str());
            let from_in = in_wave.contains(e.from.as_str());
            if into && !done.contains(&e.from) {
                callers.insert(e.from.clone());
                api.entry(e.to.clone())
                    .or_default()
                    .extend(e.uses.iter().cloned());
            }
            if from_in && stays.contains(e.to.as_str()) {
                callbacks.push(Callback {
                    from: e.from.clone(),
                    to: e.to.clone(),
                    uses: e.uses.clone(),
                });
            }
        }
        // Modules with no callers left (e.g. the last wave) still expose their public functions
        // to their tests: record those.
        for m in &mods {
            if !api.contains_key(m) {
                if let Some(f) = map.file(m) {
                    let public: BTreeSet<String> = f
                        .functions
                        .iter()
                        .filter(|x| x.qualified == x.name && !x.name.starts_with('_'))
                        .map(|x| x.name.clone())
                        .collect();
                    if !public.is_empty() {
                        api.insert(m.clone(), public);
                    }
                }
            }
        }
        let callers: Vec<String> = callers.into_iter().collect();
        let mut record_from: BTreeSet<String> = BTreeSet::new();
        for m in &mods {
            if let Some(info) = map.modules.get(m) {
                record_from.extend(info.tested_by.iter().cloned());
            }
        }
        let mut ks: Vec<String> = mods
            .iter()
            .flat_map(|m| {
                kernels
                    .get(m.as_str())
                    .into_iter()
                    .flat_map(move |v| v.iter().map(move |k| format!("{m}:{k}")))
            })
            .collect();
        ks.sort();
        waves.push(Wave {
            index: i + 1,
            code_lines: mods
                .iter()
                .map(|m| lines.get(m.as_str()).copied().unwrap_or(0))
                .sum(),
            api: api
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().collect()))
                .collect(),
            mechanism: mechanism(map, &callers),
            callers,
            callbacks,
            record_from: record_from.into_iter().collect(),
            kernels: ks,
            suite: format!("wave-{}", i + 1),
            modules: mods,
        });
    }

    let final_boundary: Vec<Callback> = map
        .edges
        .iter()
        .filter(|e| stays.contains(e.from.as_str()) && port.contains(e.to.as_str()))
        .map(|e| Callback {
            from: e.from.clone(),
            to: e.to.clone(),
            uses: e.uses.clone(),
        })
        .collect();
    let ported_lines = port.iter().map(|p| lines.get(p).copied().unwrap_or(0)).sum();
    let staying_lines = a
        .modules
        .iter()
        .filter(|m| matches!(m.verdict, Verdict::Keep | Verdict::Defer))
        .map(|m| m.code_lines)
        .sum();
    let mut deferred: Vec<String> = a
        .modules
        .iter()
        .filter(|m| m.verdict == Verdict::Defer)
        .map(|m| m.path.clone())
        .collect();
    deferred.sort();
    Plan {
        schema: 1,
        waves,
        ported_lines,
        staying_lines,
        final_boundary,
        deferred,
    }
}

/// Markdown version of the plan (`.rra/plan.md`).
#[must_use]
pub fn markdown(p: &Plan) -> String {
    let mut o = String::from("# Migration plan\n\n");
    let total = p.ported_lines + p.staying_lines;
    #[allow(clippy::cast_precision_loss)]
    let share = if total == 0 {
        0.0
    } else {
        p.ported_lines as f64 * 100.0 / total as f64
    };
    let _ = writeln!(
        o,
        "{} waves; {} lines of code move to Rust ({share:.0}%), {} stay. After the last wave, {} dependencies cross from the original into Rust.\n",
        p.waves.len(),
        p.ported_lines,
        p.staying_lines,
        p.final_boundary.len()
    );
    for w in &p.waves {
        let _ = writeln!(
            o,
            "## Wave {} ({} modules, {} lines)\n",
            w.index,
            w.modules.len(),
            w.code_lines
        );
        for m in &w.modules {
            let api = w.api.get(m).map(|v| v.join(", ")).unwrap_or_default();
            let _ = writeln!(
                o,
                "- `{m}`{}",
                if api.is_empty() {
                    String::new()
                } else {
                    format!(": exposes {api}")
                }
            );
        }
        if !w.callers.is_empty() {
            let _ = writeln!(
                o,
                "\nCalled from {} module(s) that stay for now. {}.",
                w.callers.len(),
                w.mechanism
            );
        }
        if !w.callbacks.is_empty() {
            let _ = writeln!(
                o,
                "\nCalls back into the original (design these away if you can):"
            );
            for c in &w.callbacks {
                let _ = writeln!(o, "- `{}` → `{}` ({})", c.from, c.to, c.uses.join(", "));
            }
        }
        if !w.kernels.is_empty() {
            let _ = writeln!(
                o,
                "\nNumeric kernels: {}. Compare with a tolerance (or aim for bit-exact).",
                w.kernels.join(", ")
            );
        }
        if !w.record_from.is_empty() {
            let _ = writeln!(
                o,
                "\nRecord behavior from: {}.",
                w.record_from
                    .iter()
                    .map(|t| format!("`{t}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let _ = writeln!(o, "\nNext: `rra port --wave {}`\n", w.index);
    }
    if !p.deferred.is_empty() {
        let _ = writeln!(o, "## Waiting for a decision\n");
        for d in &p.deferred {
            let _ = writeln!(o, "- `{d}`");
        }
    }
    o
}

/// The files of a port context pack.
pub struct Pack {
    /// `(relative path, content)`.
    pub files: Vec<(String, String)>,
}

/// Build the context pack for one wave: everything an agent needs to port it and prove it.
#[must_use]
#[allow(clippy::too_many_lines)] // a document
pub fn pack(map: &RepoMap, a: &Assessment, p: &Plan, wave: &Wave, root: &std::path::Path) -> Pack {
    let mut files = Vec::new();
    let mut o = String::new();
    let _ = writeln!(o, "# Port wave {}: {}\n", wave.index, wave.modules.join(", "));
    let _ = writeln!(
        o,
        "Goal: a Rust crate that does exactly what these modules do for the code that calls them, proven with `rra`. \
         Behavior is the spec: when the original is odd, the port is odd the same way.\n"
    );
    let earlier: Vec<String> = p
        .waves
        .iter()
        .filter(|w| w.index < wave.index)
        .flat_map(|w| w.modules.clone())
        .collect();
    if !earlier.is_empty() {
        let _ = writeln!(
            o,
            "Already ported in earlier waves (depend on their Rust versions, not on the originals): {}\n",
            earlier.join(", ")
        );
    }
    let _ = writeln!(o, "## What to expose\n");
    for (m, api) in wave.api.iter().filter(|(_, a)| !a.is_empty()) {
        let _ = writeln!(o, "- `{m}`: {}", api.join(", "));
    }
    let _ = writeln!(
        o,
        "\nCallers that stay in the original: {}.",
        if wave.callers.is_empty() {
            "none".into()
        } else {
            wave.callers.join(", ")
        }
    );
    let _ = writeln!(o, "\nBoundary: {}.", wave.mechanism);
    if !wave.callbacks.is_empty() {
        let _ = writeln!(
            o,
            "\n## Calls back into the original\n\nThese cross the boundary in the wrong direction. Prefer passing data in; otherwise port the dependency too.\n"
        );
        for c in &wave.callbacks {
            let _ = writeln!(o, "- `{}` → `{}`: {}", c.from, c.to, c.uses.join(", "));
        }
    }
    let _ = writeln!(o, "\n## Modules\n");
    for m in &wave.modules {
        let Some(f) = map.file(m) else { continue };
        let ma = a.modules.iter().find(|x| &x.path == m);
        let _ = writeln!(
            o,
            "### `{m}` ({:?}, {} lines of code)\n",
            f.language, f.code_lines
        );
        if let Some(ma) = ma {
            let _ = writeln!(
                o,
                "Assessment: {:?}, value {}, risk {}. {}\n",
                ma.verdict,
                ma.value,
                ma.risk,
                ma.reasons.join("; ")
            );
        }
        if !f.functions.is_empty() {
            let _ = writeln!(o, "| function | line | complexity |\n|---|---:|---:|");
            for x in &f.functions {
                let _ = writeln!(o, "| `{}` | {} | {} |", x.qualified, x.line, x.complexity);
            }
            o.push('\n');
        }
        if !f.risks.is_empty() {
            let _ = writeln!(o, "Porting risks:");
            for r in f.risks.iter().take(30) {
                let _ = writeln!(o, "- line {}: {} (`{}`)", r.line, r.tag, r.detail);
            }
            o.push('\n');
        }
        let ext: Vec<String> = f
            .imports
            .iter()
            .filter_map(|i| match &i.resolved {
                rra_map::Resolved::External {
                    ecosystem,
                    package,
                    stdlib: false,
                } => {
                    let key = format!("{ecosystem}:{package}");
                    let rust = a
                        .externals
                        .iter()
                        .find(|e| e.package == key)
                        .and_then(|e| e.rust.clone());
                    Some(format!("`{key}` → {}", rust.unwrap_or_else(|| "?".into())))
                }
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !ext.is_empty() {
            let _ = writeln!(o, "Third-party: {}\n", ext.join("; "));
        }
        let src = std::fs::read_to_string(root.join(m)).unwrap_or_default();
        if src.len() < 60_000 {
            let _ = writeln!(
                o,
                "<details><summary>Source</summary>\n\n```\n{src}\n```\n</details>\n"
            );
        } else {
            let _ = writeln!(o, "Source: `{m}` ({} bytes, read it from the repo)\n", src.len());
        }
        let fns: Vec<String> = wave.api.get(m).cloned().unwrap_or_default();
        let numeric = f
            .risks
            .iter()
            .any(|r| r.tag == "numeric" || r.tag == "numeric-kernel");
        if fns.is_empty() {
            continue;
        }
        if let Some((name, body)) = rra_map::driver_template(f.language, m, &fns, numeric) {
            let slug = m.replace(['/', '.'], "_");
            files.push((format!("drivers/{slug}/{name}"), body));
        }
    }
    let tests: Vec<String> = wave
        .record_from
        .iter()
        .filter(|t| map.file(t).is_some_and(|f| f.kind == FileKind::Test))
        .cloned()
        .collect();
    let _ = writeln!(
        o,
        "## Steps\n\n\
1. **Record the original.** Generated drivers are in `drivers/` (one per module; fill in the TODOs for compiled languages). \
Write calls to the exposed functions into a JSONL file: from the tests ({}), from real use (the shim's `record` mode), and edge cases. Then \
`rra capture --suite {s} --inputs calls.jsonl -- <driver>`.\n\
2. **Port.** A Rust crate with a `call(name, args) -> Result<serde_json::Value, String>` that dispatches to the ported functions, \
and a driver binary around it (see docs/PROTOCOL.md). Keep numbers exact (`serde_json` with `float_roundtrip`).\n\
3. **Verify** until 100%: `rra verify --suite {s} --candidate rust -- ./target/release/<driver>`.\n\
4. **Hunt**: `rra fuzz --from {s} --into {s}-fuzz --candidate ./target/release/<driver> -- <original driver>` (add `--keep-types` for typed APIs).\n\
5. **Measure the suite**: `rra mutants` with `suites = [\"{s}\", \"{s}-fuzz\"]`; add calls where mutants survive.\n\
6. **Switch**: route the callers through the shim (`record` → `shadow` → `rust`) or `rra bridge`; `rra gate`; a human runs `rra approve`.\n",
        if tests.is_empty() {
            "none import these modules: record real use".into()
        } else {
            tests.join(", ")
        },
        s = wave.suite
    );
    files.insert(0, ("CONTEXT.md".into(), o));
    let toml = format!(
        "# Add to rra.toml once the port exists\n[[suite]]\nname = \"{s}\"\ncandidate = [\"./target/release/CHANGE-ME-driver\"]\n\n[[suite]]\nname = \"{s}-fuzz\"\ncandidate = [\"./target/release/CHANGE-ME-driver\"]\n",
        s = wave.suite
    );
    files.push(("rra.toml.snippet".into(), toml));
    Pack { files }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn waves_follow_dependencies_and_expose_what_stays_uses() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        fs::create_dir_all(r.join("g")).unwrap();
        fs::create_dir_all(r.join("tests")).unwrap();
        fs::write(r.join("g/__init__.py"), "").unwrap();
        fs::write(
            r.join("g/vec.py"),
            "def add(a, b):\n    return a + b\n\ndef scale(a, k):\n    return a * k\n",
        )
        .unwrap();
        fs::write(r.join("g/physics.py"), "from g.vec import add\nfrom g.config import GRAVITY\n\ndef step(p, v):\n    return add(p, v) + GRAVITY\n").unwrap();
        fs::write(
            r.join("g/config.py"),
            "import pygame\nGRAVITY = 9.8\ndef window():\n    return pygame.display\n",
        )
        .unwrap();
        fs::write(r.join("g/main.py"), "import pygame\nfrom g.physics import step\nfrom g.vec import scale\n\ndef loop():\n    step(1, 2)\n    scale(1, 2)\n").unwrap();
        fs::write(r.join("tests/test_vec.py"), "from g.vec import add\n").unwrap();
        let map = rra_map::map_repo(r);
        let a = rra_assess::assess(&map, None, &[]);
        let p = plan(&map, &a);
        let names: Vec<Vec<String>> = p.waves.iter().map(|w| w.modules.clone()).collect();
        assert_eq!(
            names,
            vec![vec!["g/vec.py".to_string()], vec!["g/physics.py".to_string()]],
            "{:#?}",
            a.modules
        );
        let w1 = &p.waves[0];
        // After wave 1, physics (not yet ported) and main (stays) use vec.
        assert_eq!(w1.api["g/vec.py"], vec!["add", "scale"]);
        assert_eq!(w1.callers, vec!["g/main.py", "g/physics.py"]);
        assert!(w1.mechanism.contains("rra bridge python"));
        assert_eq!(w1.record_from, vec!["tests/test_vec.py"]);
        let w2 = &p.waves[1];
        assert_eq!(w2.api["g/physics.py"], vec!["step"]);
        assert_eq!(
            w2.callbacks.len(),
            1,
            "physics reads GRAVITY from a module that stays"
        );
        assert_eq!(w2.callbacks[0].to, "g/config.py");
        assert!(
            p.final_boundary
                .iter()
                .any(|c| c.from == "g/main.py" && c.to == "g/vec.py")
        );
        let pack = pack(&map, &a, &p, w2, r);
        let names: Vec<&str> = pack.files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec!["CONTEXT.md", "drivers/g_physics_py/driver.py", "rra.toml.snippet"]
        );
        assert!(pack.files[0].1.contains("Calls back into the original"));
        assert!(
            pack.files[1].1.contains("import_module(\"g.physics\")") && pack.files[1].1.contains("\"step\"")
        );
        assert!(markdown(&p).contains("## Wave 2"));
    }
}
