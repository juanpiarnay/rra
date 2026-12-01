//! Printing a repo map: summary, DOT and Mermaid.

use rra_map::{FileKind, RepoMap};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Human summary.
#[allow(clippy::too_many_lines)] // one section per line of output
pub fn summary(m: &RepoMap) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "{} files, {} lines", m.total_files(), m.total_lines());
    let _ = writeln!(
        o,
        "  {:<12} {:>6} {:>9} {:>12}",
        "language", "files", "lines", "source code"
    );
    for (lang, s) in &m.languages {
        let _ = writeln!(
            o,
            "  {:<12} {:>6} {:>9} {:>12}",
            format!("{lang:?}"),
            s.files,
            s.lines,
            s.source_code_lines
        );
    }
    let mut kinds: BTreeMap<FileKind, usize> = BTreeMap::new();
    for f in &m.files {
        *kinds.entry(f.kind).or_default() += 1;
    }
    let k: Vec<String> = kinds
        .iter()
        .map(|(k, n)| format!("{k:?} {n}").to_lowercase())
        .collect();
    let _ = writeln!(o, "by kind: {}", k.join(", "));
    let depth = m.modules.values().map(|x| x.level).max().unwrap_or(0);
    let largest = m.cycles.iter().map(Vec::len).max().unwrap_or(0);
    let _ = writeln!(
        o,
        "graph: {} source files, {} dependencies, {} cycles{}, depth {}",
        m.modules.len(),
        m.edges.len(),
        m.cycles.len(),
        if largest > 0 {
            format!(" (largest: {largest} files)")
        } else {
            String::new()
        },
        depth
    );
    let entries: Vec<&str> = m
        .files
        .iter()
        .filter(|f| f.entry && f.kind == FileKind::Source)
        .map(|f| f.path.as_str())
        .collect();
    if !entries.is_empty() {
        let _ = writeln!(
            o,
            "entry points: {}{}",
            entries.iter().take(8).copied().collect::<Vec<_>>().join(", "),
            if entries.len() > 8 { ", …" } else { "" }
        );
    }
    let mut hubs: Vec<(&String, usize)> = m
        .modules
        .iter()
        .map(|(p, x)| (p, x.fan_in))
        .filter(|(_, n)| *n > 0)
        .collect();
    hubs.sort_by_key(|(p, n)| (std::cmp::Reverse(*n), (*p).clone()));
    if !hubs.is_empty() {
        let _ = writeln!(o, "most depended on:");
        for (p, n) in hubs.iter().take(6) {
            let _ = writeln!(o, "  {n:>4}  {p}");
        }
    }
    let mut ext: Vec<(&String, usize)> = m
        .externals
        .iter()
        .filter(|(_, e)| !e.stdlib)
        .map(|(k, e)| (k, e.files))
        .collect();
    ext.sort_by_key(|(k, n)| (std::cmp::Reverse(*n), (*k).clone()));
    if !ext.is_empty() {
        let list: Vec<String> = ext.iter().take(12).map(|(k, n)| format!("{k} ({n})")).collect();
        let _ = writeln!(o, "external packages: {}", list.join(", "));
    }
    let mut risks: BTreeMap<&str, (usize, std::collections::BTreeSet<&str>)> = BTreeMap::new();
    for f in m.files.iter().filter(|f| f.kind == FileKind::Source) {
        for r in &f.risks {
            let e = risks.entry(r.tag.as_str()).or_default();
            e.0 += 1;
            e.1.insert(f.path.as_str());
        }
    }
    if !risks.is_empty() {
        let mut v: Vec<_> = risks.into_iter().collect();
        v.sort_by_key(|(t, (_, fs))| (std::cmp::Reverse(fs.len()), *t));
        let list: Vec<String> = v
            .iter()
            .map(|(t, (_, fs))| format!("{t} ({} files)", fs.len()))
            .collect();
        let _ = writeln!(o, "porting risks: {}", list.join(", "));
    }
    if !m.unresolved.is_empty() {
        let _ = writeln!(
            o,
            "unresolved local imports: {} (e.g. {})",
            m.unresolved.len(),
            m.unresolved[0]
        );
    }
    o
}

fn id(p: &str) -> String {
    p.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Graphviz DOT of the source dependency graph.
pub fn dot(m: &RepoMap) -> String {
    let mut o = String::from("digraph rra {\n  rankdir=LR;\n  node [shape=box, fontsize=10];\n");
    for (p, x) in &m.modules {
        let _ = writeln!(o, "  {} [label=\"{p}\\nlevel {}\"];", id(p), x.level);
    }
    for e in &m.edges {
        let _ = writeln!(
            o,
            "  {} -> {} [tooltip=\"{}\"];",
            id(&e.from),
            id(&e.to),
            e.uses.join(", ")
        );
    }
    o.push_str("}\n");
    o
}

/// Mermaid flowchart of the source dependency graph.
pub fn mermaid(m: &RepoMap) -> String {
    let mut o = String::from("flowchart LR\n");
    for p in m.modules.keys() {
        let _ = writeln!(o, "  {}[\"{p}\"]", id(p));
    }
    for e in &m.edges {
        let _ = writeln!(o, "  {} --> {}", id(&e.from), id(&e.to));
    }
    o
}
