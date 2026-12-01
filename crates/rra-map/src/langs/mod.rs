//! Language packs: the only place in `rra-map` that knows about specific languages.
//!
//! Each pack is data (node kinds for functions, classes, decisions, identifiers; call, import
//! and node patterns that signal a porting risk) plus three small functions: how to read an
//! import, how to name a function, and how to resolve an import to files of the repo.

use crate::{FileKind, RawImport, Resolved};
use rra_core::Language;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use tree_sitter::Node;

/// What the generic walker needs to know about a language.
pub struct Spec {
    /// Function-like nodes.
    pub functions: &'static [&'static str],
    /// Class-like nodes that qualify the methods inside them.
    pub containers: &'static [&'static str],
    /// Nodes that add one to cyclomatic complexity.
    pub decisions: &'static [&'static str],
    /// Binary-operator nodes; `&&`/`||`/`and`/`or` inside them add one.
    pub binary: &'static [&'static str],
    /// Identifier-like leaves (used to see which symbols a file uses).
    pub idents: &'static [&'static str],
    /// Call nodes, with the field that holds the callee.
    pub calls: &'static [(&'static str, &'static str)],
    /// Callee (full text or last `.`/`::` segment) → risk tag.
    pub risky_calls: &'static [(&'static str, &'static str)],
    /// Import prefix → risk tag.
    pub risky_imports: &'static [(&'static str, &'static str)],
    /// Node kind → risk tag.
    pub risky_kinds: &'static [(&'static str, &'static str)],
    /// Comment nodes (excluded from code lines).
    pub comments: &'static [&'static str],
}

/// Tree-sitter grammar for a file.
pub fn grammar(lang: Language, path: &Path) -> Option<tree_sitter::Language> {
    Some(match lang {
        Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        Language::TypeScript => {
            if path.extension().is_some_and(|e| e == "tsx") {
                tree_sitter_typescript::LANGUAGE_TSX.into()
            } else {
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
            }
        }
        Language::Python => tree_sitter_python::LANGUAGE.into(),
        Language::Go => tree_sitter_go::LANGUAGE.into(),
        Language::C => tree_sitter_c::LANGUAGE.into(),
        Language::Cpp => tree_sitter_cpp::LANGUAGE.into(),
        Language::Ruby => tree_sitter_ruby::LANGUAGE.into(),
        Language::Php => tree_sitter_php::LANGUAGE_PHP.into(),
        _ => return None,
    })
}

const JS: Spec = Spec {
    functions: &[
        "function_declaration",
        "generator_function_declaration",
        "method_definition",
        "function_expression",
        "arrow_function",
        "function",
    ],
    containers: &["class_declaration", "class"],
    decisions: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "do_statement",
        "switch_case",
        "catch_clause",
        "ternary_expression",
    ],
    binary: &["binary_expression"],
    idents: &[
        "identifier",
        "property_identifier",
        "shorthand_property_identifier",
        "shorthand_property_identifier_pattern",
        "type_identifier",
    ],
    calls: &[("call_expression", "function"), ("new_expression", "constructor")],
    risky_calls: &[
        ("eval", "dynamic-code"),
        ("Function", "dynamic-code"),
        ("setPrototypeOf", "metaprogramming"),
        ("defineProperty", "metaprogramming"),
        ("Proxy", "metaprogramming"),
        ("Worker", "concurrency"),
        ("fetch", "network"),
        ("XMLHttpRequest", "network"),
        ("querySelector", "gui"),
        ("getElementById", "gui"),
        ("createElement", "gui"),
        ("spawn", "process"),
        ("exec", "process"),
        ("execSync", "process"),
        ("readFileSync", "filesystem"),
        ("writeFileSync", "filesystem"),
        ("readFile", "filesystem"),
        ("writeFile", "filesystem"),
    ],
    risky_imports: &[
        ("child_process", "process"),
        ("node:child_process", "process"),
        ("fs", "filesystem"),
        ("node:fs", "filesystem"),
        ("fs/promises", "filesystem"),
        ("http", "network"),
        ("https", "network"),
        ("net", "network"),
        ("node:http", "network"),
        ("worker_threads", "concurrency"),
        ("cluster", "concurrency"),
        ("react", "gui"),
        ("react-dom", "gui"),
        ("vue", "gui"),
        ("express", "network"),
        ("axios", "network"),
        ("ffi-napi", "ffi"),
        ("bindings", "ffi"),
        ("vm", "dynamic-code"),
    ],
    risky_kinds: &[],
    comments: &["comment"],
};

const PY: Spec = Spec {
    functions: &["function_definition", "lambda"],
    containers: &["class_definition"],
    decisions: &[
        "if_statement",
        "elif_clause",
        "for_statement",
        "while_statement",
        "except_clause",
        "conditional_expression",
        "case_clause",
        "for_in_clause",
        "if_clause",
    ],
    binary: &["boolean_operator"],
    idents: &["identifier"],
    calls: &[("call", "function")],
    risky_calls: &[
        ("eval", "dynamic-code"),
        ("exec", "dynamic-code"),
        ("compile", "dynamic-code"),
        ("__import__", "dynamic-import"),
        ("import_module", "dynamic-import"),
        ("getattr", "reflection"),
        ("setattr", "reflection"),
        ("delattr", "reflection"),
        ("globals", "reflection"),
        ("locals", "reflection"),
        ("Thread", "concurrency"),
        ("Process", "concurrency"),
        ("system", "process"),
        ("Popen", "process"),
        ("run", "process-maybe"),
        ("open", "filesystem"),
        ("njit", "numeric-kernel"),
        ("jit", "numeric-kernel"),
        ("vectorize", "numeric-kernel"),
        ("guvectorize", "numeric-kernel"),
        ("prange", "numeric-kernel"),
        ("CDLL", "ffi"),
        ("cdll", "ffi"),
    ],
    risky_imports: &[
        ("numba", "numeric-kernel"),
        ("cython", "numeric-kernel"),
        ("numpy", "numeric"),
        ("scipy", "numeric"),
        ("pandas", "numeric"),
        ("torch", "ml-framework"),
        ("tensorflow", "ml-framework"),
        ("jax", "ml-framework"),
        ("pygame", "gui"),
        ("pyglet", "gui"),
        ("arcade", "gui"),
        ("tkinter", "gui"),
        ("PyQt5", "gui"),
        ("PyQt6", "gui"),
        ("PySide6", "gui"),
        ("kivy", "gui"),
        ("matplotlib", "gui"),
        ("ctypes", "ffi"),
        ("cffi", "ffi"),
        ("threading", "concurrency"),
        ("multiprocessing", "concurrency"),
        ("asyncio", "concurrency"),
        ("concurrent", "concurrency"),
        ("socket", "network"),
        ("requests", "network"),
        ("urllib", "network"),
        ("http", "network"),
        ("aiohttp", "network"),
        ("subprocess", "process"),
        ("pickle", "serialization"),
        ("importlib", "dynamic-import"),
        ("inspect", "reflection"),
        ("sqlite3", "database"),
        ("sqlalchemy", "database"),
    ],
    risky_kinds: &[
        ("global_statement", "global-state"),
        ("nonlocal_statement", "global-state"),
    ],
    comments: &["comment"],
};

const GO: Spec = Spec {
    functions: &["function_declaration", "method_declaration", "func_literal"],
    containers: &[],
    decisions: &[
        "if_statement",
        "for_statement",
        "expression_case",
        "type_case",
        "communication_case",
    ],
    binary: &["binary_expression"],
    idents: &[
        "identifier",
        "field_identifier",
        "type_identifier",
        "package_identifier",
    ],
    calls: &[("call_expression", "function")],
    risky_calls: &[
        ("Pointer", "unsafe"),
        ("Command", "process"),
        ("ValueOf", "reflection"),
        ("TypeOf", "reflection"),
    ],
    risky_imports: &[
        ("unsafe", "unsafe"),
        ("C", "ffi"),
        ("reflect", "reflection"),
        ("net", "network"),
        ("net/http", "network"),
        ("os/exec", "process"),
        ("syscall", "unsafe"),
        ("sync", "concurrency"),
        ("database/sql", "database"),
    ],
    risky_kinds: &[
        ("go_statement", "concurrency"),
        ("channel_type", "concurrency"),
        ("select_statement", "concurrency"),
        ("goto_statement", "goto"),
    ],
    comments: &["comment"],
};

const C: Spec = Spec {
    functions: &["function_definition"],
    containers: &["class_specifier", "struct_specifier", "namespace_definition"],
    decisions: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "do_statement",
        "case_statement",
        "conditional_expression",
        "catch_clause",
        "for_range_loop",
    ],
    binary: &["binary_expression"],
    idents: &[
        "identifier",
        "field_identifier",
        "type_identifier",
        "namespace_identifier",
    ],
    calls: &[("call_expression", "function")],
    risky_calls: &[
        ("malloc", "manual-memory"),
        ("calloc", "manual-memory"),
        ("realloc", "manual-memory"),
        ("free", "manual-memory"),
        ("memcpy", "manual-memory"),
        ("setjmp", "control-flow"),
        ("longjmp", "control-flow"),
        ("pthread_create", "concurrency"),
        ("signal", "process"),
        ("fork", "process"),
        ("system", "process"),
        ("dlopen", "ffi"),
        ("va_start", "varargs"),
        ("fopen", "filesystem"),
        ("socket", "network"),
    ],
    risky_imports: &[
        ("<pthread.h>", "concurrency"),
        ("<setjmp.h>", "control-flow"),
        ("<signal.h>", "process"),
        ("<thread>", "concurrency"),
        ("<sys/socket.h>", "network"),
        ("<dlfcn.h>", "ffi"),
    ],
    risky_kinds: &[
        ("goto_statement", "goto"),
        ("gnu_asm_expression", "inline-asm"),
        ("union_specifier", "unsafe"),
        ("preproc_function_def", "macros"),
        ("pointer_expression", "pointers"),
        ("template_declaration", "templates"),
    ],
    comments: &["comment"],
};

const RB: Spec = Spec {
    functions: &["method", "singleton_method", "lambda", "block", "do_block"],
    containers: &["class", "module", "singleton_class"],
    decisions: &[
        "if",
        "unless",
        "elsif",
        "while",
        "until",
        "for",
        "when",
        "rescue",
        "conditional",
        "if_modifier",
        "unless_modifier",
        "while_modifier",
        "rescue_modifier",
    ],
    binary: &["binary"],
    idents: &["identifier", "constant"],
    calls: &[("call", "method")],
    risky_calls: &[
        ("eval", "dynamic-code"),
        ("instance_eval", "metaprogramming"),
        ("class_eval", "metaprogramming"),
        ("module_eval", "metaprogramming"),
        ("define_method", "metaprogramming"),
        ("method_missing", "metaprogramming"),
        ("send", "reflection"),
        ("public_send", "reflection"),
        ("const_get", "reflection"),
        ("instance_variable_get", "reflection"),
        ("system", "process"),
        ("spawn", "process"),
    ],
    risky_imports: &[
        ("socket", "network"),
        ("net/http", "network"),
        ("thread", "concurrency"),
        ("open3", "process"),
        ("fiddle", "ffi"),
        ("ffi", "ffi"),
        ("active_record", "database"),
        ("rails", "framework"),
    ],
    risky_kinds: &[("subshell", "process"), ("global_variable", "global-state")],
    comments: &["comment"],
};

const PHP: Spec = Spec {
    functions: &[
        "function_definition",
        "method_declaration",
        "anonymous_function",
        "arrow_function",
    ],
    containers: &["class_declaration", "trait_declaration", "interface_declaration"],
    decisions: &[
        "if_statement",
        "else_if_clause",
        "for_statement",
        "foreach_statement",
        "while_statement",
        "do_statement",
        "case_statement",
        "catch_clause",
        "conditional_expression",
        "match_conditional_expression",
    ],
    binary: &["binary_expression"],
    idents: &["name"],
    calls: &[
        ("function_call_expression", "function"),
        ("member_call_expression", "name"),
        ("scoped_call_expression", "name"),
    ],
    risky_calls: &[
        ("eval", "dynamic-code"),
        ("create_function", "dynamic-code"),
        ("call_user_func", "reflection"),
        ("call_user_func_array", "reflection"),
        ("extract", "global-state"),
        ("exec", "process"),
        ("shell_exec", "process"),
        ("system", "process"),
        ("curl_exec", "network"),
        ("mysqli_query", "database"),
        ("file_get_contents", "filesystem"),
    ],
    risky_imports: &[],
    risky_kinds: &[
        ("dynamic_variable_name", "reflection"),
        ("global_declaration", "global-state"),
    ],
    comments: &["comment"],
};

/// Spec for a language, if supported.
#[must_use]
pub fn spec(lang: Language) -> Option<&'static Spec> {
    Some(match lang {
        Language::JavaScript | Language::TypeScript => &JS,
        Language::Python => &PY,
        Language::Go => &GO,
        Language::C | Language::Cpp => &C,
        Language::Ruby => &RB,
        Language::Php => &PHP,
        _ => return None,
    })
}

fn text<'a>(n: Node<'_>, src: &'a [u8]) -> &'a str {
    n.utf8_text(src).unwrap_or("")
}

fn unquote(s: &str) -> String {
    s.trim_matches(|c| c == '"' || c == '\'' || c == '`' || c == '<' || c == '>')
        .to_string()
}

fn line(n: Node<'_>) -> usize {
    n.start_position().row + 1
}

/// The name of a function node, if it has one.
pub fn fn_name(lang: Language, n: Node<'_>, src: &[u8]) -> Option<String> {
    if let Some(name) = n.child_by_field_name("name") {
        return Some(text(name, src).to_string());
    }
    match lang {
        Language::JavaScript | Language::TypeScript => {
            // const f = () => …  /  obj.f = function () …  /  exports.f = …
            let p = n.parent()?;
            match p.kind() {
                "variable_declarator" => p.child_by_field_name("name").map(|x| text(x, src).to_string()),
                "assignment_expression" => {
                    let l = p.child_by_field_name("left")?;
                    let t = text(l, src);
                    Some(t.rsplit('.').next().unwrap_or(t).to_string())
                }
                "pair" => p.child_by_field_name("key").map(|x| unquote(text(x, src))),
                _ => None,
            }
        }
        Language::C | Language::Cpp => {
            let mut d = n.child_by_field_name("declarator")?;
            for _ in 0..8 {
                match d.kind() {
                    "identifier"
                    | "field_identifier"
                    | "qualified_identifier"
                    | "destructor_name"
                    | "operator_name" => {
                        return Some(text(d, src).to_string());
                    }
                    _ => d = d.child_by_field_name("declarator")?,
                }
            }
            None
        }
        _ => None,
    }
}

/// Name of a class-like container.
pub fn container_name(n: Node<'_>, src: &[u8]) -> Option<String> {
    n.child_by_field_name("name").map(|x| text(x, src).to_string())
}

/// Receiver type of a Go method (`func (s *Scanner) Next()` → `Scanner`).
pub fn go_receiver(n: Node<'_>, src: &[u8]) -> Option<String> {
    let r = n.child_by_field_name("receiver")?;
    let t = text(r, src);
    let ty = t
        .trim_matches(|c| c == '(' || c == ')')
        .split_whitespace()
        .last()?;
    Some(
        ty.trim_start_matches('*')
            .split('[')
            .next()
            .unwrap_or(ty)
            .to_string(),
    )
}

/// Imports found at node `n` (called for every node).
#[allow(clippy::too_many_lines)] // one arm per language construct
pub fn imports(lang: Language, n: Node<'_>, src: &[u8], out: &mut Vec<RawImport>) {
    let push = |out: &mut Vec<RawImport>, spec: String, names: Vec<String>, system: bool| {
        if !spec.is_empty() {
            out.push(RawImport {
                spec,
                names,
                line: line(n),
                system,
            });
        }
    };
    match (lang, n.kind()) {
        (Language::JavaScript | Language::TypeScript, "import_statement" | "export_statement") => {
            if let Some(s) = n.child_by_field_name("source") {
                let mut names = Vec::new();
                collect_kinds(n, src, &["identifier"], &mut names);
                push(out, unquote(text(s, src)), names, false);
            }
        }
        (Language::JavaScript | Language::TypeScript, "call_expression") => {
            let f = n.child_by_field_name("function").map_or("", |f| text(f, src));
            if f == "require" || f == "import" {
                if let Some(a) = n.child_by_field_name("arguments").and_then(|a| a.named_child(0)) {
                    if a.kind() == "string" {
                        push(out, unquote(text(a, src)), Vec::new(), false);
                    }
                }
            }
        }
        (Language::Python, "import_statement") => {
            let mut c = n.walk();
            for ch in n.named_children(&mut c) {
                let name = if ch.kind() == "aliased_import" {
                    ch.child_by_field_name("name")
                } else {
                    Some(ch)
                };
                if let Some(name) = name {
                    push(out, text(name, src).to_string(), Vec::new(), false);
                }
            }
        }
        (Language::Python, "import_from_statement") => {
            if let Some(m) = n.child_by_field_name("module_name") {
                let mut names = Vec::new();
                let mut c = n.walk();
                for ch in n.children_by_field_name("name", &mut c) {
                    let nm = if ch.kind() == "aliased_import" {
                        ch.child_by_field_name("name").unwrap_or(ch)
                    } else {
                        ch
                    };
                    names.push(text(nm, src).to_string());
                }
                push(out, text(m, src).to_string(), names, false);
            }
        }
        (Language::Go, "import_spec") => {
            if let Some(p) = n.child_by_field_name("path") {
                push(out, unquote(text(p, src)), Vec::new(), false);
            }
        }
        (Language::C | Language::Cpp, "preproc_include") => {
            if let Some(p) = n.child_by_field_name("path") {
                let system = p.kind() == "system_lib_string";
                let t = text(p, src);
                push(
                    out,
                    if system { t.to_string() } else { unquote(t) },
                    Vec::new(),
                    system,
                );
            }
        }
        (Language::Ruby, "call") => {
            let m = n.child_by_field_name("method").map_or("", |m| text(m, src));
            if matches!(m, "require" | "require_relative" | "load" | "autoload") {
                if let Some(a) = n.child_by_field_name("arguments") {
                    let mut c = a.walk();
                    for ch in a.named_children(&mut c) {
                        if ch.kind() == "string" {
                            let s = unquote(text(ch, src));
                            let spec = if m == "require_relative" {
                                format!("./{s}")
                            } else {
                                s
                            };
                            push(out, spec, Vec::new(), false);
                        }
                    }
                }
            }
        }
        (
            Language::Php,
            "require_expression"
            | "require_once_expression"
            | "include_expression"
            | "include_once_expression",
        ) => {
            // `require __DIR__ . '/x.php'` → the string part
            let mut parts = Vec::new();
            collect_kinds(n, src, &["string", "encapsed_string"], &mut parts);
            if let Some(s) = parts.last() {
                let s = unquote(s);
                let rel = if s.starts_with('/') { format!(".{s}") } else { s };
                push(out, rel, Vec::new(), false);
            }
        }
        (Language::Php, "namespace_use_clause") => {
            // `use Foo\Bar`, `use function Foo\bar`, `use Foo\Bar as Baz`: the qualified name.
            let mut names = Vec::new();
            collect_kinds(n, src, &["qualified_name", "name"], &mut names);
            if let Some(spec) = names.iter().max_by_key(|x| x.len()) {
                push(
                    out,
                    format!("use:{}", spec.trim_start_matches('\\')),
                    Vec::new(),
                    false,
                );
            }
        }
        _ => {}
    }
}

fn collect_kinds(n: Node<'_>, src: &[u8], kinds: &[&str], out: &mut Vec<String>) {
    let mut stack = vec![n];
    while let Some(x) = stack.pop() {
        if kinds.contains(&x.kind()) {
            out.push(text(x, src).to_string());
            continue;
        }
        let mut c = x.walk();
        stack.extend(x.named_children(&mut c));
    }
}

/// Is this node an entry point marker (`if __name__ == "__main__"`, `func main`, `int main`)?
pub fn is_entry(lang: Language, n: Node<'_>, src: &[u8]) -> bool {
    match (lang, n.kind()) {
        (Language::Python, "if_statement") => n
            .child_by_field_name("condition")
            .is_some_and(|c| text(c, src).contains("__name__") && text(c, src).contains("__main__")),
        (Language::Go, "function_declaration") => n
            .child_by_field_name("name")
            .is_some_and(|x| text(x, src) == "main"),
        (Language::C | Language::Cpp, "function_definition") => {
            fn_name(lang, n, src).as_deref() == Some("main")
        }
        _ => false,
    }
}

/// Classify a file from its path and first lines.
#[must_use]
pub fn classify(path: &str, head: &str) -> FileKind {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    let dirs: Vec<&str> = p.split('/').collect();
    let in_dir = |ds: &[&str]| {
        dirs[..dirs.len().saturating_sub(1)]
            .iter()
            .any(|d| ds.contains(d))
    };
    if head.contains("DO NOT EDIT")
        || head.contains("@generated")
        || head.contains("Code generated")
        || name.ends_with("_pb2.py")
        || name.ends_with(".pb.go")
        || name.ends_with(".min.js")
        || name.ends_with(".d.ts")
    {
        return FileKind::Generated;
    }
    if in_dir(&[
        "vendor",
        "third_party",
        "third-party",
        "external",
        "deps",
        "node_modules",
    ]) {
        return FileKind::Vendor;
    }
    if in_dir(&[
        "test",
        "tests",
        "__tests__",
        "spec",
        "testing",
        "testdata",
        "t",
        "fuzz",
        "ossfuzz",
        "fuzzing",
    ]) || name.starts_with("test_")
        || name.ends_with("_test.py")
        || name.ends_with("_test.go")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.ends_with("_spec.rb")
        || name.ends_with("_test.rb")
        || name == "conftest.py"
    {
        return FileKind::Test;
    }
    if in_dir(&["bench", "benches", "benchmark", "benchmarks"]) || name.starts_with("bench") {
        return FileKind::Bench;
    }
    if in_dir(&[
        "example", "examples", "demo", "demos", "docs", "doc", "sample", "samples", "contrib",
    ]) {
        return FileKind::Example;
    }
    if matches!(
        name,
        "setup.py" | "noxfile.py" | "tasks.py" | "gulpfile.js" | "gruntfile.js" | "rakefile" | "configure.py"
    ) || name.starts_with('.')
        || name.ends_with(".config.js")
        || name.ends_with(".config.ts")
        || name.ends_with(".config.mjs")
        || in_dir(&["scripts", "tools", "build", ".github", "ci"])
    {
        return FileKind::Build;
    }
    FileKind::Source
}

// ---------------------------------------------------------------------------------------------
// Resolution: import spec → files of the repo, or an external package.

/// What the resolvers know about the repo.
#[derive(Default)]
pub struct Index {
    /// All mapped files.
    pub files: HashSet<String>,
    /// Python import roots (`""` = repo root, `src`, …).
    pub py_roots: Vec<String>,
    /// Go module path from go.mod.
    pub go_module: Option<String>,
    /// Go package dir → non-test files.
    pub go_pkgs: BTreeMap<String, Vec<String>>,
    /// C include dirs.
    pub c_include: Vec<String>,
    /// PHP PSR-4 prefixes → dirs.
    pub psr4: Vec<(String, String)>,
    /// Basename → files, for header ↔ implementation pairing.
    pub by_stem: HashMap<String, Vec<String>>,
    /// Package dir → its `package.json` `main` file.
    pub js_main: HashMap<String, String>,
    /// Repo root on disk (to recognise data files: `require('./x.json')`).
    pub root: std::path::PathBuf,
}

fn is_header(p: &str) -> bool {
    Path::new(p).extension().is_some_and(|e| {
        e.eq_ignore_ascii_case("h") || e.eq_ignore_ascii_case("hpp") || e.eq_ignore_ascii_case("hh")
    })
}

fn dir_of(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Join and normalise `a/b` + `../c` → `a/c`.
#[must_use]
pub fn join(base: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

const PY_STDLIB: &[&str] = &[
    "__future__",
    "abc",
    "argparse",
    "array",
    "ast",
    "asyncio",
    "base64",
    "bisect",
    "builtins",
    "calendar",
    "cmath",
    "collections",
    "colorsys",
    "concurrent",
    "contextlib",
    "copy",
    "csv",
    "ctypes",
    "dataclasses",
    "datetime",
    "decimal",
    "difflib",
    "enum",
    "errno",
    "functools",
    "gc",
    "getopt",
    "glob",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "importlib",
    "inspect",
    "io",
    "itertools",
    "json",
    "logging",
    "math",
    "multiprocessing",
    "numbers",
    "operator",
    "os",
    "pathlib",
    "pickle",
    "platform",
    "pprint",
    "queue",
    "random",
    "re",
    "shutil",
    "signal",
    "socket",
    "sqlite3",
    "statistics",
    "string",
    "struct",
    "subprocess",
    "sys",
    "tempfile",
    "textwrap",
    "threading",
    "time",
    "timeit",
    "tkinter",
    "traceback",
    "types",
    "typing",
    "unicodedata",
    "unittest",
    "urllib",
    "uuid",
    "warnings",
    "weakref",
    "xml",
    "zipfile",
    "zlib",
];
const RUBY_STDLIB: &[&str] = &[
    "base64",
    "benchmark",
    "bigdecimal",
    "cgi",
    "csv",
    "date",
    "digest",
    "erb",
    "etc",
    "fileutils",
    "find",
    "forwardable",
    "io",
    "ipaddr",
    "json",
    "logger",
    "monitor",
    "net",
    "open3",
    "openssl",
    "optparse",
    "ostruct",
    "pathname",
    "pp",
    "securerandom",
    "set",
    "shellwords",
    "singleton",
    "socket",
    "stringio",
    "strscan",
    "tempfile",
    "time",
    "timeout",
    "tmpdir",
    "uri",
    "weakref",
    "yaml",
    "zlib",
];
const NODE_BUILTINS: &[&str] = &[
    "assert",
    "buffer",
    "child_process",
    "cluster",
    "crypto",
    "dns",
    "events",
    "fs",
    "http",
    "https",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "querystring",
    "readline",
    "stream",
    "string_decoder",
    "timers",
    "tls",
    "url",
    "util",
    "vm",
    "worker_threads",
    "zlib",
];

fn external(lang: Language, spec: &str) -> Resolved {
    let (eco, std, pkg) = match lang {
        Language::Python => {
            let top = spec.trim_start_matches('.').split('.').next().unwrap_or(spec);
            ("pypi", PY_STDLIB.contains(&top), top.to_string())
        }
        Language::JavaScript | Language::TypeScript => {
            let s = spec.trim_start_matches("node:");
            let pkg = if s.starts_with('@') {
                s.splitn(3, '/').take(2).collect::<Vec<_>>().join("/")
            } else {
                s.split('/').next().unwrap_or(s).to_string()
            };
            (
                "npm",
                spec.starts_with("node:") || NODE_BUILTINS.contains(&pkg.as_str()),
                pkg,
            )
        }
        Language::Go => {
            let first = spec.split('/').next().unwrap_or(spec);
            let pkg = if first.contains('.') {
                spec.splitn(4, '/').take(3).collect::<Vec<_>>().join("/")
            } else {
                spec.to_string()
            };
            ("go", !first.contains('.'), pkg)
        }
        Language::C | Language::Cpp => ("c", spec.starts_with('<'), spec.to_string()),
        Language::Ruby => {
            let top = spec.split('/').next().unwrap_or(spec);
            ("gem", RUBY_STDLIB.contains(&top), top.to_string())
        }
        Language::Php => (
            "composer",
            // A name without a namespace is a PHP built-in (RuntimeException, Closure…).
            !spec.contains('\\'),
            spec.trim_start_matches("use:")
                .split('\\')
                .take(2)
                .collect::<Vec<_>>()
                .join("\\"),
        ),
        _ => ("?", false, spec.to_string()),
    };
    Resolved::External {
        ecosystem: eco.into(),
        package: pkg,
        stdlib: std,
    }
}

/// Resolve one import of `file`.
#[must_use]
#[allow(clippy::too_many_lines)] // one arm per language
pub fn resolve(lang: Language, idx: &Index, file: &str, imp: &RawImport) -> Resolved {
    let dir = dir_of(file);
    let exists = |p: &str| idx.files.contains(p);
    let first = |cands: Vec<String>| cands.into_iter().find(|c| exists(c));
    let found = match lang {
        Language::JavaScript | Language::TypeScript => {
            if imp.spec.starts_with('.') || imp.spec.starts_with('/') {
                let base = join(dir, &imp.spec);
                let b = base.trim_end_matches(".js");
                let mut c = vec![base.clone()];
                for ext in ["js", "ts", "tsx", "jsx", "mjs", "cjs", "mts", "cts"] {
                    c.push(format!("{base}.{ext}"));
                    c.push(format!("{b}.{ext}"));
                }
                for ext in ["js", "ts", "tsx", "mjs", "cjs"] {
                    c.push(join(&base, &format!("index.{ext}")));
                }
                if let Some(main) = idx.js_main.get(&base) {
                    c.push(main.clone());
                }
                first(c).map(|f| vec![f])
            } else {
                None
            }
        }
        Language::Python => {
            let dots = imp.spec.chars().take_while(|&c| c == '.').count();
            let rest = &imp.spec[dots..];
            let bases: Vec<String> = if dots > 0 {
                let mut d = dir.to_string();
                for _ in 1..dots {
                    d = dir_of(&d).to_string();
                }
                vec![d]
            } else {
                // Package roots, then the file's own directory (how a script imports siblings).
                let mut b = idx.py_roots.clone();
                b.push(dir.to_string());
                b
            };
            let mut hits = Vec::new();
            for b in &bases {
                let path = if rest.is_empty() {
                    b.clone()
                } else {
                    join(b, &rest.replace('.', "/"))
                };
                let module = first(vec![format!("{path}.py"), join(&path, "__init__.py")]);
                if let Some(m) = module {
                    hits.push(m);
                    // `from pkg import submodule`
                    for n in &imp.names {
                        if let Some(sub) = first(vec![
                            join(&path, &format!("{n}.py")),
                            join(&join(&path, n), "__init__.py"),
                        ]) {
                            hits.push(sub);
                        }
                    }
                    break;
                }
            }
            (!hits.is_empty()).then_some(hits)
        }
        Language::Go => idx.go_module.as_ref().and_then(|m| {
            let rel = imp.spec.strip_prefix(m.as_str())?.trim_start_matches('/');
            idx.go_pkgs.get(rel).cloned()
        }),
        Language::C | Language::Cpp => {
            if imp.system {
                None
            } else {
                let mut c = vec![join(dir, &imp.spec)];
                c.extend(idx.c_include.iter().map(|d| join(d, &imp.spec)));
                first(c).map(|h| {
                    // A header stands for its implementation: foo.h → foo.c / foo.cc / foo.cpp.
                    let stem = h
                        .rsplit('/')
                        .next()
                        .unwrap_or(&h)
                        .rsplit_once('.')
                        .map_or(h.as_str(), |(s, _)| s)
                        .to_string();
                    let mut v = vec![h.clone()];
                    if let Some(impls) = idx.by_stem.get(&stem) {
                        v.extend(impls.iter().filter(|f| *f != &h && !is_header(f)).cloned());
                    }
                    v
                })
            }
        }
        Language::Ruby => {
            let spec = imp.spec.trim_end_matches(".rb");
            let mut c = Vec::new();
            if spec.starts_with('.') {
                c.push(format!("{}.rb", join(dir, spec)));
            } else {
                for root in ["lib", "", "app", "src"] {
                    c.push(format!("{}.rb", join(root, spec)));
                }
            }
            first(c).map(|f| vec![f])
        }
        Language::Php => {
            if let Some(ns) = imp.spec.strip_prefix("use:") {
                idx.psr4.iter().find_map(|(prefix, d)| {
                    let rest = ns.strip_prefix(prefix.as_str())?;
                    first(vec![format!("{}.php", join(d, &rest.replace('\\', "/")))]).map(|f| vec![f])
                })
            } else {
                first(vec![join(dir, &imp.spec), join("", &imp.spec)]).map(|f| vec![f])
            }
        }
        _ => None,
    };
    if found.is_none() && (imp.spec.starts_with('.') || imp.spec.starts_with('/')) {
        let p = join(dir, &imp.spec);
        if !p.is_empty() && idx.root.join(&p).is_file() {
            return Resolved::Asset { path: p };
        }
    }
    match found {
        Some(files) => Resolved::Files { files },
        None if lang == Language::Python && imp.spec.starts_with('.') => Resolved::Unresolved,
        None if (lang == Language::JavaScript || lang == Language::TypeScript)
            && imp.spec.starts_with('.') =>
        {
            Resolved::Unresolved
        }
        None if (lang == Language::C || lang == Language::Cpp) && !imp.system => Resolved::Unresolved,
        None => external(lang, &imp.spec),
    }
}

/// Build the resolver index from the mapped files.
pub fn index(root: &Path, files: &[(String, Language)]) -> Index {
    let mut idx = Index {
        files: files.iter().map(|(f, _)| f.clone()).collect(),
        root: root.to_path_buf(),
        ..Index::default()
    };
    // package.json "main" for every package dir (the root one included).
    let mut pkg_dirs: Vec<String> = vec![String::new()];
    pkg_dirs.extend(
        files
            .iter()
            .filter(|(_, l)| matches!(l, Language::JavaScript | Language::TypeScript))
            .map(|(f, _)| dir_of(f).to_string()),
    );
    pkg_dirs.sort();
    pkg_dirs.dedup();
    for d in pkg_dirs {
        if let Ok(t) = std::fs::read_to_string(root.join(&d).join("package.json")) {
            if let Some(main) = serde_json::from_str::<serde_json::Value>(&t)
                .ok()
                .and_then(|v| v["main"].as_str().map(String::from))
            {
                idx.js_main.insert(d.clone(), join(&d, &main));
            }
        }
    }
    // Python roots: the repo root, `src/`, and the parent of every top-level package.
    let mut roots: Vec<String> = vec![String::new(), "src".into(), "lib".into()];
    for (f, l) in files {
        if *l == Language::Python && f.ends_with("__init__.py") {
            let pkg = dir_of(f);
            let parent = dir_of(pkg);
            if !idx.files.contains(&join(parent, "__init__.py")) && !roots.contains(&parent.to_string()) {
                roots.push(parent.to_string());
            }
        }
    }
    idx.py_roots = roots;
    if let Ok(gomod) = std::fs::read_to_string(root.join("go.mod")) {
        idx.go_module = gomod
            .lines()
            .find_map(|l| l.strip_prefix("module ").map(|m| m.trim().to_string()));
    }
    for (f, l) in files {
        if *l == Language::Go && !f.ends_with("_test.go") {
            idx.go_pkgs
                .entry(dir_of(f).to_string())
                .or_default()
                .push(f.clone());
        }
        if matches!(l, Language::C | Language::Cpp) {
            let stem = f
                .rsplit('/')
                .next()
                .unwrap_or(f)
                .rsplit_once('.')
                .map_or(f.as_str(), |(s, _)| s)
                .to_string();
            idx.by_stem.entry(stem).or_default().push(f.clone());
            let d = dir_of(f);
            if d.rsplit('/').next() == Some("include") && !idx.c_include.contains(&d.to_string()) {
                idx.c_include.push(d.to_string());
            }
        }
    }
    idx.c_include.insert(0, String::new());
    if let Ok(c) = std::fs::read_to_string(root.join("composer.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&c) {
            if let Some(m) = v["autoload"]["psr-4"].as_object() {
                for (prefix, d) in m {
                    if let Some(d) = d.as_str() {
                        idx.psr4
                            .push((prefix.clone(), d.trim_end_matches('/').to_string()));
                    }
                }
            }
        }
    }
    idx
}

/// Is `tag` from the import `spec` a risk?
#[must_use]
pub fn import_risk(spec_: &Spec, import: &str) -> Option<&'static str> {
    let top = import.trim_start_matches("node:");
    spec_.risky_imports.iter().find_map(|(p, tag)| {
        (top == *p || top.starts_with(&format!("{p}.")) || top.starts_with(&format!("{p}/"))).then_some(*tag)
    })
}

/// A starting driver for the ORIGINAL module, in its own language, exposing `functions` over
/// the driver protocol (docs/PROTOCOL.md). Dynamic languages dispatch by name; Go and C get a
/// `switch` to fill in. Returns `(file name, source)`.
#[must_use]
#[allow(clippy::too_many_lines)] // one template per language
pub fn driver_template(
    lang: Language,
    module: &str,
    functions: &[String],
    numeric: bool,
) -> Option<(String, String)> {
    let list = functions
        .iter()
        .map(|f| format!("\"{f}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let stem = module.rsplit('/').next().unwrap_or(module);
    let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
    Some(match lang {
        Language::Python => {
            let dotted = module
                .trim_end_matches(".py")
                .trim_end_matches("/__init__")
                .replace('/', ".");
            let dotted = dotted.strip_prefix("src.").unwrap_or(&dotted).to_string();
            (
                "driver.py".into(),
                format!(
                    r#""""rra driver for {module} (generated by `rra port`; edit freely).
Protocol: one JSON request per line on stdin -> one JSON response per line on stdout."""
import importlib, json, math, sys
mod = importlib.import_module("{dotted}")  # run from the repo root, or adjust sys.path
EXPOSED = {{{list}}}
NUMPY_ARGS = {numpy}  # numeric code (numba, numpy) wants arrays, not JSON lists

def dec(a):
    if NUMPY_ARGS and isinstance(a, list):
        import numpy as np
        try:
            return np.asarray(a, dtype=float)
        except (TypeError, ValueError):
            return a
    return a

def enc(v):  # JSON can't carry NaN/Infinity: send them as strings; tuples become lists
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if v != v else ("Infinity" if v > 0 else "-Infinity")
    if isinstance(v, (list, tuple)):
        return [enc(x) for x in v]
    if isinstance(v, dict):
        return {{str(k): enc(x) for k, x in v.items()}}
    if hasattr(v, "tolist"):  # numpy arrays and scalars
        return enc(v.tolist())
    return v

for line in sys.stdin:
    r = json.loads(line)
    try:
        if r["fn"] not in EXPOSED:
            raise NameError(f"not exposed: {{r['fn']}}")
        out = {{"id": r["id"], "ok": enc(getattr(mod, r["fn"])(*[dec(a) for a in r["args"]]))}}
    except Exception as e:
        out = {{"id": r["id"], "error": f"{{type(e).__name__}}: {{e}}"}}
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
"#,
                    numpy = if numeric { "True" } else { "False" }
                ),
            )
        }
        Language::JavaScript | Language::TypeScript => (
            "driver.js".into(),
            format!(
                r"// rra driver for {module} (generated by `rra port`; edit freely). For TypeScript, run it with
// tsx/ts-node or point the require at the compiled file.
'use strict'
const mod = require('../../../{module}')
const EXPOSED = new Set([{list}])
const enc = (v) => typeof v === 'number' && !Number.isFinite(v) ? String(v) : v
require('readline').createInterface({{ input: process.stdin }}).on('line', (line) => {{
  const {{ id, fn, args }} = JSON.parse(line)
  let out
  try {{
    if (!EXPOSED.has(fn)) throw new Error(`not exposed: ${{fn}}`)
    out = {{ id, ok: enc(mod[fn](...args)) ?? null }}
  }} catch (e) {{
    out = {{ id, error: `${{e.name}}: ${{e.message}}` }}
  }}
  process.stdout.write(JSON.stringify(out) + '\n')
}})
"
            ),
        ),
        Language::Ruby => (
            "driver.rb".into(),
            format!(
                r##"# rra driver for {module} (generated by `rra port`; edit freely).
require "json"
require_relative "../../../{module}"
EXPOSED = [{list}].freeze
TARGET = Object # TODO: the module or class that defines them, e.g. MyLib
$stdout.sync = true
$stdin.each_line do |line|
  r = JSON.parse(line)
  begin
    raise NameError, "not exposed: #{{r["fn"]}}" unless EXPOSED.include?(r["fn"])
    puts JSON.generate({{ "id" => r["id"], "ok" => TARGET.send(r["fn"], *r["args"]) }})
  rescue StandardError => e
    puts JSON.generate({{ "id" => r["id"], "error" => "#{{e.class}}: #{{e.message}}" }})
  end
end
"##
            ),
        ),
        Language::Php => (
            "driver.php".into(),
            format!(
                r#"<?php
// rra driver for {module} (generated by `rra port`; edit freely).
require_once __DIR__ . '/../../../{module}';
$exposed = [{list}];
while (($line = fgets(STDIN)) !== false) {{
    $r = json_decode($line, true);
    try {{
        if (!in_array($r['fn'], $exposed, true)) throw new Error("not exposed: {{$r['fn']}}");
        $out = ['id' => $r['id'], 'ok' => call_user_func_array($r['fn'], $r['args'])];
    }} catch (Throwable $e) {{
        $out = ['id' => $r['id'], 'error' => get_class($e) . ': ' . $e->getMessage()];
    }}
    echo json_encode($out, JSON_PRESERVE_ZERO_FRACTION), "\n";
    fflush(STDOUT);
}}
"#
            ),
        ),
        Language::Go => {
            let mut cases = String::new();
            for f in functions {
                let _ = write!(
                    cases,
                    "\t\tcase \"{f}\":\n\t\t\t// TODO: decode r.Args, call {stem}.{f}(...), set ok\n\t\t\terr = fmt.Errorf(\"not wired yet\")\n"
                );
            }
            (
                "main.go".into(),
                format!(
                    r#"// rra driver for {module} (generated by `rra port`; fill in the calls).
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
)

type req struct {{
	ID   uint64            `json:"id"`
	Fn   string            `json:"fn"`
	Args []json.RawMessage `json:"args"`
}}

func main() {{
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<26)
	out := json.NewEncoder(os.Stdout)
	for in.Scan() {{
		var r req
		if json.Unmarshal(in.Bytes(), &r) != nil {{
			continue
		}}
		var ok any
		var err error
		switch r.Fn {{
{cases}		default:
			err = fmt.Errorf("not exposed: %s", r.Fn)
		}}
		if err != nil {{
			out.Encode(map[string]any{{"id": r.ID, "error": err.Error()}})
		}} else {{
			out.Encode(map[string]any{{"id": r.ID, "ok": ok}})
		}}
	}}
}}
"#
                ),
            )
        }
        Language::C | Language::Cpp => (
            "DRIVER.md".into(),
            format!(
                "# Driver for {module}\n\nC has no runtime dispatch by name: the simplest driver is a small Python script\n\
calling the compiled library through ctypes (see case-studies/polyglot/drivers/c_zlib.py in the rra repository), exposing:\n\n{}\n",
                functions
                    .iter()
                    .map(|f| format!("- `{f}`"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        ),
        _ => return None,
    })
}
