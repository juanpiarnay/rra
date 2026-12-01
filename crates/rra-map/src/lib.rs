//! `rra map`: what is in this repository, and how does it hold together?
//!
//! Every supported file (JavaScript/TypeScript, Python, Go, C/C++, Ruby, PHP) is parsed with
//! tree-sitter. For each file the map records its functions (with cyclomatic complexity), its
//! imports resolved to files of the repo or to external packages, the identifiers it uses, the
//! constructs that make porting risky (dynamic code, reflection, FFI, numeric kernels, GUI,
//! threads, manual memory…), whether it is an entry point, and what kind of file it is
//! (source, test, bench, example, build, generated, vendored).
//!
//! From the resolved imports it builds the dependency graph between source files, with the
//! symbols each edge actually uses, its strongly connected components (files that must move
//! together) and a level per file (0 = depends on nothing else in the repo).

mod langs;

use petgraph::algo::tarjan_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use rra_core::Language;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub use langs::{classify, driver_template, join};

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    /// Code the program is made of.
    Source,
    /// Tests (their calls are capture material, not port material).
    Test,
    /// Benchmarks.
    Bench,
    /// Examples, docs, demos.
    Example,
    /// Build scripts, tooling, CI.
    Build,
    /// Generated code.
    Generated,
    /// Vendored third-party code.
    Vendor,
}

/// An import as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawImport {
    /// Module specifier (`./util`, `numpy.linalg`, `<stdio.h>`, `use:App\Model`…).
    pub spec: String,
    /// Names imported explicitly (`from x import a, b`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// 1-based line.
    pub line: usize,
    /// C/C++ `<system>` include.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub system: bool,
}

/// Where an import points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "to", rename_all = "lowercase")]
pub enum Resolved {
    /// Files of this repo.
    Files {
        /// The files.
        files: Vec<String>,
    },
    /// A package from outside the repo.
    External {
        /// `pypi`, `npm`, `go`, `c`, `gem`, `composer`.
        ecosystem: String,
        /// Package name.
        package: String,
        /// Part of the language's standard library.
        stdlib: bool,
    },
    /// A data file of the repo (`require('./package.json')`).
    Asset {
        /// Path.
        path: String,
    },
    /// Looked local but no file matched.
    Unresolved,
}

/// An import with its resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Import {
    /// As written.
    #[serde(flatten)]
    pub raw: RawImport,
    /// Where it points.
    pub resolved: Resolved,
}

/// A named function or method.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Function {
    /// Name.
    pub name: String,
    /// `Class.method` (or the name).
    pub qualified: String,
    /// First line.
    pub line: usize,
    /// Number of lines.
    pub lines: usize,
    /// Cyclomatic complexity (1 + decision points).
    pub complexity: usize,
}

/// A construct that makes porting harder or riskier.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Risk {
    /// `dynamic-code`, `reflection`, `ffi`, `numeric-kernel`, `gui`, `concurrency`, …
    pub tag: String,
    /// Line.
    pub line: usize,
    /// What triggered it.
    pub detail: String,
    /// Enclosing function, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
}

/// Everything learned about one file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileFacts {
    /// Path relative to the repo, `/` separators.
    pub path: String,
    /// Language.
    pub language: Language,
    /// Purpose.
    pub kind: FileKind,
    /// All lines.
    pub lines: usize,
    /// Lines with code (not blank, not only comments).
    pub code_lines: usize,
    /// Named functions and methods.
    pub functions: Vec<Function>,
    /// Classes, structs, modules defined here.
    pub types: Vec<String>,
    /// Imports.
    pub imports: Vec<Import>,
    /// Porting risks.
    pub risks: Vec<Risk>,
    /// Has an entry point (`__main__`, `func main`, `int main`, bin/).
    pub entry: bool,
    /// Syntax errors tree-sitter recovered from.
    pub parse_errors: usize,
    /// Identifiers used (not serialised).
    #[serde(skip)]
    pub idents: HashSet<String>,
}

impl FileFacts {
    /// Names other files can refer to: top-level functions and types. Methods are reached
    /// through values, and common method names would make every file look connected.
    #[must_use]
    pub fn defines(&self) -> BTreeSet<&str> {
        self.functions
            .iter()
            .filter(|f| f.qualified == f.name)
            .map(|f| f.name.as_str())
            .chain(self.types.iter().map(String::as_str))
            .collect()
    }
}

/// A dependency between two files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    /// Importing file.
    pub from: String,
    /// Imported file.
    pub to: String,
    /// Names defined in `to` that `from` uses.
    pub uses: Vec<String>,
}

/// Graph facts about one source file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModuleInfo {
    /// Strongly connected component id (files that depend on each other).
    pub scc: usize,
    /// 0 = depends on no other source file; otherwise 1 + the deepest dependency.
    pub level: usize,
    /// Source files that import it.
    pub fan_in: usize,
    /// Source files it imports.
    pub fan_out: usize,
    /// Test files that import it.
    pub tested_by: Vec<String>,
}

/// An external package and how much it is used.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExternalUse {
    /// Ecosystem.
    pub ecosystem: String,
    /// Standard library.
    pub stdlib: bool,
    /// Source files that import it.
    pub files: usize,
}

/// Per-language totals.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LanguageStats {
    /// Files.
    pub files: usize,
    /// Lines.
    pub lines: usize,
    /// Code lines of source files.
    pub source_code_lines: usize,
}

/// The output of `rra map` (serialised to `.rra/map.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoMap {
    /// Schema version of this document.
    pub schema: u32,
    /// Absolute path that was mapped.
    pub root: PathBuf,
    /// Totals per language.
    pub languages: BTreeMap<Language, LanguageStats>,
    /// Every recognised file, sorted by path.
    pub files: Vec<FileFacts>,
    /// Dependencies between source files.
    pub edges: Vec<Edge>,
    /// Dependencies from tests to source files.
    pub test_edges: Vec<Edge>,
    /// Graph facts per source file.
    pub modules: BTreeMap<String, ModuleInfo>,
    /// Components with more than one file (dependency cycles).
    pub cycles: Vec<Vec<String>>,
    /// External packages (`ecosystem:package`).
    pub externals: BTreeMap<String, ExternalUse>,
    /// Imports that looked local but matched no file.
    pub unresolved: Vec<String>,
}

impl RepoMap {
    /// Total number of recognised files.
    #[must_use]
    pub fn total_files(&self) -> usize {
        self.files.len()
    }

    /// Total number of lines across recognised files.
    #[must_use]
    pub fn total_lines(&self) -> usize {
        self.files.iter().map(|f| f.lines).sum()
    }

    /// Facts for a path.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&FileFacts> {
        self.files.iter().find(|f| f.path == path)
    }
}

/// Directories never worth mapping, on top of `.gitignore`.
const SKIP_DIRS: &[&str] = &[
    ".rra",
    ".git",
    "target",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    "dist",
    "build",
];

const MAX_BYTES: u64 = 2_000_000;

/// Parse one file.
#[must_use]
#[allow(clippy::too_many_lines)] // one walk, one place
pub fn analyze(lang: Language, path: &str, src: &str) -> FileFacts {
    let head: String = src.lines().take(5).collect::<Vec<_>>().join("\n");
    let mut facts = FileFacts {
        path: path.to_string(),
        language: lang,
        kind: classify(path, &head),
        lines: src.lines().count(),
        code_lines: src.lines().filter(|l| !l.trim().is_empty()).count(),
        functions: Vec::new(),
        types: Vec::new(),
        imports: Vec::new(),
        risks: Vec::new(),
        entry: false,
        parse_errors: 0,
        idents: HashSet::new(),
    };
    let (Some(spec), Some(grammar)) = (langs::spec(lang), langs::grammar(lang, Path::new(path))) else {
        return facts;
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&grammar).is_err() {
        return facts;
    }
    let Some(tree) = parser.parse(src, None) else {
        return facts;
    };
    let bytes = src.as_bytes();
    let mut code_rows: HashSet<usize> = HashSet::new();
    let mut raw: Vec<RawImport> = Vec::new();
    let mut fn_stack: Vec<usize> = Vec::new();
    let mut owners: Vec<String> = Vec::new();
    // (node, exiting, pushed_fn, pushed_owner)
    let mut stack = vec![(tree.root_node(), false, false, false)];
    while let Some((n, exiting, pushed_fn, pushed_owner)) = stack.pop() {
        if exiting {
            if pushed_fn {
                fn_stack.pop();
            }
            if pushed_owner {
                owners.pop();
            }
            continue;
        }
        let kind = n.kind();
        if n.is_error() || n.is_missing() {
            facts.parse_errors += 1;
        }
        if n.child_count() == 0 && n.end_byte() > n.start_byte() && !spec.comments.contains(&kind) {
            code_rows.insert(n.start_position().row);
        }
        let mut is_owner = false;
        if spec.containers.contains(&kind) {
            if let Some(name) = langs::container_name(n, bytes) {
                facts.types.push(name.clone());
                owners.push(name);
                is_owner = true;
            }
        }
        let mut is_fn = false;
        if spec.functions.contains(&kind) {
            if let Some(name) = langs::fn_name(lang, n, bytes) {
                let owner = langs::go_receiver(n, bytes).or_else(|| owners.last().cloned());
                let qualified = owner.map_or_else(|| name.clone(), |o| format!("{o}.{name}"));
                let start = n.start_position().row;
                facts.functions.push(Function {
                    name,
                    qualified,
                    line: start + 1,
                    lines: n.end_position().row - start + 1,
                    complexity: 1,
                });
                fn_stack.push(facts.functions.len() - 1);
                is_fn = true;
            }
        }
        let bump = |facts: &mut FileFacts, fn_stack: &[usize]| {
            if let Some(&i) = fn_stack.last() {
                facts.functions[i].complexity += 1;
            }
        };
        if spec.decisions.contains(&kind) {
            bump(&mut facts, &fn_stack);
        }
        if spec.binary.contains(&kind) {
            let op = n
                .child_by_field_name("operator")
                .and_then(|o| o.utf8_text(bytes).ok())
                .unwrap_or(if kind == "boolean_operator" { "and" } else { "" });
            if matches!(op, "&&" | "||" | "and" | "or" | "??") {
                bump(&mut facts, &fn_stack);
            }
        }
        if spec.idents.contains(&kind) {
            if let Ok(t) = n.utf8_text(bytes) {
                facts.idents.insert(t.to_string());
            }
        }
        let current = fn_stack.last().map(|&i| facts.functions[i].qualified.clone());
        let callee = spec
            .calls
            .iter()
            .find(|(k, _)| *k == kind)
            .and_then(|(_, field)| n.child_by_field_name(field))
            .and_then(|c| c.utf8_text(bytes).ok())
            .map(str::to_string)
            .or_else(|| {
                (kind == "decorator").then(|| {
                    n.utf8_text(bytes)
                        .unwrap_or("")
                        .trim_start_matches('@')
                        .split('(')
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
            });
        if let Some(callee) = callee {
            let last = callee.rsplit(['.', ':']).next().unwrap_or(&callee).trim();
            if let Some((_, tag)) = spec.risky_calls.iter().find(|(c, _)| *c == last || *c == callee) {
                facts.risks.push(Risk {
                    tag: (*tag).to_string(),
                    line: n.start_position().row + 1,
                    detail: callee.chars().take(60).collect(),
                    function: current.clone(),
                });
            }
        }
        if let Some((_, tag)) = spec.risky_kinds.iter().find(|(k, _)| *k == kind) {
            facts.risks.push(Risk {
                tag: (*tag).to_string(),
                line: n.start_position().row + 1,
                detail: kind.to_string(),
                function: current,
            });
        }
        langs::imports(lang, n, bytes, &mut raw);
        if langs::is_entry(lang, n, bytes) {
            facts.entry = true;
        }
        stack.push((n, true, is_fn, is_owner));
        let mut c = n.walk();
        let children: Vec<_> = n.children(&mut c).collect();
        for ch in children.into_iter().rev() {
            stack.push((ch, false, false, false));
        }
    }
    facts.code_lines = code_rows.len();
    for r in &raw {
        if let Some(tag) = langs::import_risk(spec, &r.spec) {
            facts.risks.push(Risk {
                tag: tag.to_string(),
                line: r.line,
                detail: format!("import {}", r.spec),
                function: None,
            });
        }
    }
    let p = path.to_ascii_lowercase();
    if p.starts_with("bin/")
        || p.starts_with("exe/")
        || p.contains("/bin/")
        || p.ends_with("/main.go")
        || p == "main.go"
    {
        facts.entry = true;
    }
    facts.risks.truncate(500);
    facts.imports = raw
        .into_iter()
        .map(|raw| Import {
            raw,
            resolved: Resolved::Unresolved,
        })
        .collect();
    facts
}

fn walk(root: &Path) -> Vec<(String, Language, PathBuf)> {
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_some_and(|t| t.is_dir()) && SKIP_DIRS.contains(&name.as_ref()))
        })
        .build();
    let mut out = Vec::new();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(language) = Language::from_path(path) else {
            continue;
        };
        if entry.metadata().is_ok_and(|m| m.len() > MAX_BYTES) {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push((rel, language, path.to_path_buf()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Map the repository rooted at `root`.
#[must_use]
#[allow(clippy::too_many_lines)] // walk → parse → resolve → graph
pub fn map_repo(root: &Path) -> RepoMap {
    let found = walk(root);
    let mut files: Vec<FileFacts> = found
        .iter()
        .filter_map(|(rel, lang, abs)| {
            let src = std::fs::read_to_string(abs).ok()?;
            Some(analyze(*lang, rel, &src))
        })
        .collect();

    let idx = langs::index(
        root,
        &files
            .iter()
            .map(|f| (f.path.clone(), f.language))
            .collect::<Vec<_>>(),
    );
    let mut unresolved = Vec::new();
    let mut externals: BTreeMap<String, ExternalUse> = BTreeMap::new();
    for f in &mut files {
        let mut seen_ext = HashSet::new();
        for imp in &mut f.imports {
            imp.resolved = langs::resolve(f.language, &idx, &f.path, &imp.raw);
            match &imp.resolved {
                Resolved::Unresolved => {
                    unresolved.push(format!("{}:{} {}", f.path, imp.raw.line, imp.raw.spec));
                }
                Resolved::External {
                    ecosystem,
                    package,
                    stdlib,
                } if f.kind == FileKind::Source => {
                    let key = format!("{ecosystem}:{package}");
                    if seen_ext.insert(key.clone()) {
                        let e = externals.entry(key).or_insert_with(|| ExternalUse {
                            ecosystem: ecosystem.clone(),
                            stdlib: *stdlib,
                            files: 0,
                        });
                        e.files += 1;
                    }
                }
                _ => {}
            }
        }
    }

    // Edges, with the symbols they carry.
    let pos: HashMap<String, usize> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.path.clone(), i))
        .collect();
    let mut edges = Vec::new();
    let mut test_edges = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut add = |a: usize,
                   b: usize,
                   explicit: &[String],
                   files: &[FileFacts],
                   edges: &mut Vec<Edge>,
                   test_edges: &mut Vec<Edge>| {
        if a == b || !seen.insert((a, b)) {
            return;
        }
        let (fa, fb) = (&files[a], &files[b]);
        let uses: Vec<String> = fb
            .defines()
            .into_iter()
            .filter(|d| fa.idents.contains(*d) || explicit.iter().any(|e| e == d))
            .map(str::to_string)
            .collect();
        let e = Edge {
            from: fa.path.clone(),
            to: fb.path.clone(),
            uses,
        };
        match (fa.kind, fb.kind) {
            (FileKind::Source, FileKind::Source) => edges.push(e),
            (FileKind::Test, FileKind::Source) => test_edges.push(e),
            _ => {}
        }
    };
    for (a, f) in files.iter().enumerate() {
        for imp in &f.imports {
            if let Resolved::Files { files: targets } = &imp.resolved {
                for t in targets {
                    if let Some(&b) = pos.get(t) {
                        add(a, b, &imp.raw.names, &files, &mut edges, &mut test_edges);
                    }
                }
            }
        }
    }
    // Go: files of one package see each other without imports.
    for pkg in idx.go_pkgs.values() {
        for x in pkg {
            for y in pkg {
                if let (Some(&a), Some(&b)) = (pos.get(x), pos.get(y)) {
                    let fb = &files[b];
                    if a != b && fb.defines().iter().any(|d| files[a].idents.contains(*d)) {
                        add(a, b, &[], &files, &mut edges, &mut test_edges);
                    }
                }
            }
        }
    }

    // Graph over source files.
    let sources: Vec<&FileFacts> = files.iter().filter(|f| f.kind == FileKind::Source).collect();
    let mut g: DiGraph<&str, ()> = DiGraph::new();
    let node: HashMap<&str, NodeIndex> = sources
        .iter()
        .map(|f| (f.path.as_str(), g.add_node(f.path.as_str())))
        .collect();
    for e in &edges {
        if let (Some(&a), Some(&b)) = (node.get(e.from.as_str()), node.get(e.to.as_str())) {
            g.update_edge(a, b, ());
        }
    }
    let sccs = tarjan_scc(&g); // dependencies before dependents
    let mut scc_of: HashMap<NodeIndex, usize> = HashMap::new();
    for (i, c) in sccs.iter().enumerate() {
        for &n in c {
            scc_of.insert(n, i);
        }
    }
    let mut level = vec![0usize; sccs.len()];
    for (i, c) in sccs.iter().enumerate() {
        let mut l = 0;
        for &n in c {
            for d in g.neighbors(n) {
                let j = scc_of[&d];
                if j != i {
                    l = l.max(level[j] + 1);
                }
            }
        }
        level[i] = l;
    }
    let mut modules: BTreeMap<String, ModuleInfo> = BTreeMap::new();
    for (path, &n) in &node {
        modules.insert(
            (*path).to_string(),
            ModuleInfo {
                scc: scc_of[&n],
                level: level[scc_of[&n]],
                fan_in: g.neighbors_directed(n, petgraph::Direction::Incoming).count(),
                fan_out: g.neighbors(n).count(),
                tested_by: Vec::new(),
            },
        );
    }
    for e in &test_edges {
        if let Some(m) = modules.get_mut(&e.to) {
            m.tested_by.push(e.from.clone());
        }
    }
    let mut cycles: Vec<Vec<String>> = sccs
        .iter()
        .filter(|c| c.len() > 1)
        .map(|c| {
            let mut v: Vec<String> = c.iter().map(|&n| g[n].to_string()).collect();
            v.sort();
            v
        })
        .collect();
    cycles.sort();

    let mut languages: BTreeMap<Language, LanguageStats> = BTreeMap::new();
    for f in &files {
        let s = languages.entry(f.language).or_default();
        s.files += 1;
        s.lines += f.lines;
        if f.kind == FileKind::Source {
            s.source_code_lines += f.code_lines;
        }
    }
    edges.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
    test_edges.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
    RepoMap {
        schema: 2,
        root: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
        languages,
        files,
        edges,
        test_edges,
        modules,
        cycles,
        externals,
        unresolved,
    }
}

#[cfg(test)]
mod tests;
