//! Find mutation sites in a Rust crate.
//!
//! Two kinds of mutants:
//!
//! - **Operators**, applied everywhere outside tests: boundary and logic flips (`<` → `<=`,
//!   `==` → `!=`, `&&` → `||`, `+` → `-`), dropped negations, off-by-one integer literals,
//!   flipped booleans, and **porting traps**: swapping a method for the one a port could
//!   plausibly have used instead (`is_ascii_digit` ↔ `is_numeric`, `is_whitespace` ↔
//!   `is_ascii_whitespace`, `to_lowercase` ↔ `to_ascii_lowercase`, `trim` → `trim_start`,
//!   `starts_with` ↔ `ends_with`, `find` ↔ `rfind`, `min` ↔ `max`…).
//! - **Rules** from `rra.toml`: text or regex replacements that encode the mistakes specific to
//!   a source language (`js::trim(x)` → `x.trim()` for a JavaScript port).

use proc_macro2::LineColumn;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use syn::spanned::Spanned;
use syn::visit::Visit;

/// One mutation: replace `original` at `start..end` of `file` with `replacement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mutant {
    /// 1-based id, stable for a given crate and rule set.
    pub id: usize,
    /// File, relative to the crate, with `/` separators.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// 1-based column (in characters).
    pub column: usize,
    /// Byte offset of the replaced text.
    #[serde(skip)]
    pub start: usize,
    /// Byte offset just past the replaced text.
    #[serde(skip)]
    pub end: usize,
    /// Text replaced.
    pub original: String,
    /// Replacement text.
    pub replacement: String,
    /// Operator name: `binop`, `not`, `literal`, `bool`, `method`, or `rule:<name>`.
    pub operator: String,
    /// Enclosing function (`Type::method` or `function`), empty at module level.
    pub function: String,
}

/// A source-language-specific mistake to plant (`[[mutants.replace]]` in `rra.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplaceRule {
    /// Short name, shown in reports.
    pub name: String,
    /// Text to find (literal unless `regex = true`).
    pub find: String,
    /// Replacement (`$1`… allowed with `regex = true`).
    pub with: String,
    /// Treat `find` as a regular expression.
    #[serde(default)]
    pub regex: bool,
    /// Only in this file (relative to the crate).
    #[serde(default)]
    pub file: Option<String>,
}

/// Method swaps a port could plausibly get wrong.
const METHOD_SWAPS: &[(&str, &str)] = &[
    ("is_ascii_digit", "is_numeric"),
    ("is_numeric", "is_ascii_digit"),
    ("is_ascii_whitespace", "is_whitespace"),
    ("is_whitespace", "is_ascii_whitespace"),
    ("is_ascii_alphabetic", "is_alphabetic"),
    ("is_alphabetic", "is_ascii_alphabetic"),
    ("is_ascii_alphanumeric", "is_alphanumeric"),
    ("is_alphanumeric", "is_ascii_alphanumeric"),
    ("is_ascii_uppercase", "is_uppercase"),
    ("is_ascii_lowercase", "is_lowercase"),
    ("to_ascii_lowercase", "to_lowercase"),
    ("to_lowercase", "to_ascii_lowercase"),
    ("to_ascii_uppercase", "to_uppercase"),
    ("to_uppercase", "to_ascii_uppercase"),
    ("eq_ignore_ascii_case", "eq"),
    ("trim", "trim_start"),
    ("trim_start", "trim"),
    ("trim_end", "trim"),
    ("trim_matches", "trim_start_matches"),
    ("trim_start_matches", "trim_matches"),
    ("trim_end_matches", "trim_matches"),
    ("starts_with", "ends_with"),
    ("ends_with", "starts_with"),
    ("find", "rfind"),
    ("rfind", "find"),
    ("split_once", "rsplit_once"),
    ("rsplit_once", "split_once"),
    ("min", "max"),
    ("max", "min"),
    ("first", "last"),
    ("last", "first"),
    ("saturating_sub", "wrapping_sub"),
    ("floor", "trunc"),
    ("trunc", "floor"),
    ("round", "trunc"),
    ("ceil", "round"),
];

fn has_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg")
                && a.parse_args::<syn::Meta>()
                    .is_ok_and(|m| m.path().is_ident("test")))
    })
}

struct Finder<'a> {
    file: &'a str,
    src: &'a str,
    lines: Vec<usize>,
    fns: Vec<String>,
    owner: Vec<String>,
    tests: Vec<(usize, usize)>,
    spans: Vec<(usize, usize, String)>,
    out: Vec<Mutant>,
}

impl Finder<'_> {
    fn offset(&self, lc: LineColumn) -> Option<usize> {
        let line_start = *self.lines.get(lc.line.checked_sub(1)?)?;
        let rest = self.src.get(line_start..)?;
        let mut off = line_start;
        for (n, c) in rest.chars().enumerate() {
            if n == lc.column {
                return Some(off);
            }
            if c == '\n' {
                return None;
            }
            off += c.len_utf8();
        }
        (lc.column == rest.chars().count()).then_some(off)
    }

    fn add(&mut self, start: usize, original: &str, replacement: &str, operator: &str) {
        let end = start + original.len();
        if self.src.get(start..end) != Some(original) {
            return; // span didn't map cleanly: skip rather than corrupt the file
        }
        let line = self.lines.partition_point(|&l| l <= start);
        let col = self.src[self.lines[line - 1]..start].chars().count() + 1;
        self.out.push(Mutant {
            id: 0,
            file: self.file.to_string(),
            line,
            column: col,
            start,
            end,
            original: original.to_string(),
            replacement: replacement.to_string(),
            operator: operator.to_string(),
            function: self.fns.last().cloned().unwrap_or_default(),
        });
    }

    fn at(&mut self, span: proc_macro2::Span, original: &str, replacement: &str, operator: &str) {
        if let Some(start) = self.offset(span.start()) {
            self.add(start, original, replacement, operator);
        }
    }

    fn fn_region(&mut self, start: proc_macro2::Span, end: proc_macro2::Span) {
        if let (Some(a), Some(b), Some(name)) = (
            self.offset(start.start()),
            self.offset(end.end()),
            self.fns.last(),
        ) {
            self.spans.push((a, b, name.clone()));
        }
    }

    /// Innermost function containing byte `i`.
    fn function_at(&self, i: usize) -> String {
        self.spans
            .iter()
            .filter(|(a, b, _)| *a <= i && i < *b)
            .min_by_key(|(a, b, _)| b - a)
            .map(|(_, _, n)| n.clone())
            .unwrap_or_default()
    }

    fn test_region(&mut self, start: proc_macro2::Span, end: proc_macro2::Span) {
        if let (Some(a), Some(b)) = (self.offset(start.start()), self.offset(end.end())) {
            self.tests.push((a, b));
        }
    }
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        if has_test_attr(&m.attrs) {
            if let Some((brace, _)) = &m.content {
                self.test_region(m.mod_token.span, brace.span.close());
            }
            return;
        }
        syn::visit::visit_item_mod(self, m);
    }

    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        if has_test_attr(&f.attrs) {
            self.test_region(f.sig.fn_token.span, f.block.brace_token.span.close());
            return;
        }
        self.fns.push(f.sig.ident.to_string());
        self.fn_region(f.sig.fn_token.span, f.block.brace_token.span.close());
        syn::visit::visit_item_fn(self, f);
        self.fns.pop();
    }

    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        if has_test_attr(&i.attrs) {
            return;
        }
        let name = match &*i.self_ty {
            syn::Type::Path(p) => p
                .path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.owner.push(name);
        syn::visit::visit_item_impl(self, i);
        self.owner.pop();
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        if has_test_attr(&f.attrs) {
            return;
        }
        let owner = self.owner.last().cloned().unwrap_or_default();
        self.fns.push(if owner.is_empty() {
            f.sig.ident.to_string()
        } else {
            format!("{owner}::{}", f.sig.ident)
        });
        self.fn_region(f.sig.fn_token.span, f.block.brace_token.span.close());
        syn::visit::visit_impl_item_fn(self, f);
        self.fns.pop();
    }

    // Types (array lengths, const generics) are not behavior: mutating them only breaks the build.
    fn visit_type(&mut self, _: &'ast syn::Type) {}

    fn visit_expr_binary(&mut self, e: &'ast syn::ExprBinary) {
        use syn::BinOp as B;
        let (text, to) = match e.op {
            B::Lt(_) => ("<", "<="),
            B::Le(_) => ("<=", "<"),
            B::Gt(_) => (">", ">="),
            B::Ge(_) => (">=", ">"),
            B::Eq(_) => ("==", "!="),
            B::Ne(_) => ("!=", "=="),
            B::And(_) => ("&&", "||"),
            B::Or(_) => ("||", "&&"),
            B::Add(_) => ("+", "-"),
            B::Sub(_) => ("-", "+"),
            B::AddAssign(_) => ("+=", "-="),
            B::SubAssign(_) => ("-=", "+="),
            _ => ("", ""),
        };
        if !text.is_empty() {
            self.at(e.op.span(), text, to, "binop");
        }
        syn::visit::visit_expr_binary(self, e);
    }

    fn visit_expr_unary(&mut self, e: &'ast syn::ExprUnary) {
        if let syn::UnOp::Not(t) = e.op {
            self.at(t.span, "!", "", "not");
        }
        syn::visit::visit_expr_unary(self, e);
    }

    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        let name = e.method.to_string();
        for (from, to) in METHOD_SWAPS {
            if *from == name {
                self.at(e.method.span(), from, to, "method");
            }
        }
        syn::visit::visit_expr_method_call(self, e);
    }

    fn visit_expr_lit(&mut self, e: &'ast syn::ExprLit) {
        match &e.lit {
            syn::Lit::Int(i) => {
                let text = i.token().to_string();
                let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
                let suffix = &text[digits.len()..];
                if !digits.is_empty() && (suffix.is_empty() || suffix.starts_with(['u', 'i'])) {
                    if let Ok(v) = digits.parse::<u128>() {
                        let span = i.span();
                        self.at(span, &text, &format!("{}{suffix}", v + 1), "literal");
                        if v > 0 {
                            self.at(span, &text, &format!("{}{suffix}", v - 1), "literal");
                        }
                    }
                }
            }
            syn::Lit::Bool(b) => {
                let (from, to) = if b.value {
                    ("true", "false")
                } else {
                    ("false", "true")
                };
                self.at(b.span, from, to, "bool");
            }
            _ => {}
        }
    }
}

fn line_starts(src: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(src.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out)?;
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    Ok(())
}

/// Find every mutant in `crate_dir/src`, except files under the `skip` prefixes (relative to
/// the crate, e.g. `src/bin`) and test code. Rule mutants come first; ids start at 1.
pub fn discover(crate_dir: &Path, skip: &[String], rules: &[ReplaceRule]) -> Result<Vec<Mutant>, String> {
    let mut files = Vec::new();
    rs_files(&crate_dir.join("src"), &mut files).map_err(|e| format!("{}: {e}", crate_dir.display()))?;
    let compiled: Vec<(&ReplaceRule, Option<regex::Regex>)> = rules
        .iter()
        .map(|r| {
            let re = if r.regex {
                Some(regex::Regex::new(&r.find).map_err(|e| format!("rule `{}`: {e}", r.name))?)
            } else {
                None
            };
            Ok((r, re))
        })
        .collect::<Result<_, String>>()?;

    let mut by_rule = Vec::new();
    let mut by_op = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(crate_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if skip.iter().any(|s| rel.starts_with(s.trim_end_matches('/'))) {
            continue;
        }
        let src = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
        let ast = syn::parse_file(&src).map_err(|e| format!("{rel}: {e}"))?;
        let mut f = Finder {
            file: &rel,
            src: &src,
            lines: line_starts(&src),
            fns: Vec::new(),
            owner: Vec::new(),
            tests: Vec::new(),
            spans: Vec::new(),
            out: Vec::new(),
        };
        f.visit_file(&ast);
        by_op.append(&mut f.out);

        let tests = f.tests.clone();
        let in_tests = |i: usize| tests.iter().any(|&(a, b)| a <= i && i < b);
        for (rule, re) in &compiled {
            if rule.file.as_deref().is_some_and(|x| x != rel) {
                continue;
            }
            let hits: Vec<(usize, String, String)> = if let Some(re) = re {
                re.captures_iter(&src)
                    .filter_map(|c| {
                        let m = c.get(0)?;
                        let mut with = String::new();
                        c.expand(&rule.with, &mut with);
                        Some((m.start(), m.as_str().to_string(), with))
                    })
                    .collect()
            } else {
                src.match_indices(rule.find.as_str())
                    .map(|(i, m)| (i, m.to_string(), rule.with.clone()))
                    .collect()
            };
            for (start, original, with) in hits {
                if in_tests(start) {
                    continue;
                }
                let before = f.out.len();
                f.add(start, &original, &with, &format!("rule:{}", rule.name));
                let name = f.function_at(start);
                if let Some(m) = f.out.get_mut(before) {
                    m.function = name;
                }
            }
        }
        by_rule.append(&mut f.out);
    }
    by_op.sort_by(|a, b| (&a.file, a.start, &a.replacement).cmp(&(&b.file, b.start, &b.replacement)));
    let mut all = by_rule;
    all.extend(by_op);
    for (i, m) in all.iter_mut().enumerate() {
        m.id = i + 1;
    }
    Ok(all)
}

/// Apply a mutant to the source text of its file.
#[must_use]
pub fn apply(src: &str, m: &Mutant) -> String {
    format!("{}{}{}", &src[..m.start], m.replacement, &src[m.end..])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const SRC: &str = r#"
pub fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) && s.len() < 16
}

pub fn clean(s: &str) -> &str {
    js::trim(s)
}

impl Thing {
    fn first(&self) -> u8 { if self.ok == true { 1 } else { 0 } }
}

#[cfg(test)]
mod tests {
    fn t() { assert!(1 < 2 && js::trim(" ") == ""); }
}
"#;

    fn sites() -> Vec<Mutant> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/bin")).unwrap();
        std::fs::write(dir.path().join("src/lib.rs"), SRC).unwrap();
        std::fs::write(
            dir.path().join("src/bin/driver.rs"),
            "fn main() { let _ = 1 < 2; }",
        )
        .unwrap();
        let rules = [ReplaceRule {
            name: "rust-trim".into(),
            find: r"js::trim\(([a-z]+)\)".into(),
            with: "$1.trim()".into(),
            regex: true,
            file: None,
        }];
        discover(dir.path(), &["src/bin".into()], &rules).unwrap()
    }

    #[test]
    fn finds_operators_traps_and_rules_but_not_tests_or_skipped_files() {
        let ms = sites();
        let has = |op: &str, from: &str, to: &str| {
            ms.iter()
                .any(|m| m.operator == op && m.original == from && m.replacement == to)
        };
        assert_eq!(ms[0].operator, "rule:rust-trim", "rules come first");
        assert_eq!(
            (ms[0].original.as_str(), ms[0].replacement.as_str()),
            ("js::trim(s)", "s.trim()")
        );
        assert_eq!(ms[0].function, "clean");
        assert_eq!(
            ms.iter().filter(|m| m.operator.starts_with("rule:")).count(),
            1,
            "not in tests"
        );
        assert!(has("not", "!", ""));
        assert!(has("binop", "&&", "||"));
        assert!(has("binop", "<", "<="));
        assert!(has("method", "is_ascii_digit", "is_numeric"));
        assert!(has("literal", "16", "17") && has("literal", "16", "15"));
        assert!(has("literal", "0", "1") && !has("literal", "0", "-1"));
        assert!(has("bool", "true", "false"));
        assert!(ms.iter().all(|m| m.file == "src/lib.rs"), "src/bin skipped");
        let m = ms.iter().find(|m| m.original == "true").unwrap();
        assert_eq!(m.function, "Thing::first");
        assert!(
            ms.iter().all(|m| m.line < 13),
            "nothing from the test module: {ms:#?}"
        );
    }

    #[test]
    fn applying_a_mutant_replaces_exactly_its_span() {
        let ms = sites();
        let m = ms.iter().find(|m| m.original == "is_ascii_digit").unwrap();
        let out = apply(SRC, m);
        assert!(out.contains("c.is_numeric()"));
        assert_eq!(out.len(), SRC.len() - "is_ascii_digit".len() + "is_numeric".len());
        assert_eq!(m.line, 3);
        assert!(syn::parse_file(&out).is_ok());
    }
}
