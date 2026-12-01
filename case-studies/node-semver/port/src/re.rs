//! Port of `internal/re.js`.
//!
//! Sources are built exactly as in JS (same composition, same `makeSafeRegex`
//! rewriting of `\s*`, `\d+`… into bounded repetitions), then translated to
//! Rust regex syntax: JS `\s` becomes an explicit class (Rust's `\s` is a
//! different set) and `\d` becomes `[0-9]` (Rust's `\d` is Unicode digits).

use crate::js::WS_CLASS;
use regex::{Regex, RegexBuilder};
use std::collections::HashMap;
use std::sync::LazyLock;

const MAX_LENGTH: usize = 256;
const MAX_SAFE_COMPONENT_LENGTH: usize = 16;
const MAX_SAFE_BUILD_LENGTH: usize = MAX_LENGTH - 6;
const LETTERDASHNUMBER: &str = "[a-zA-Z0-9-]";

fn make_safe(value: &str) -> String {
    let mut v = value.to_string();
    for (token, max) in [
        (r"\s", 1),
        (r"\d", MAX_LENGTH),
        (LETTERDASHNUMBER, MAX_SAFE_BUILD_LENGTH),
    ] {
        v = v
            .split(&format!("{token}*"))
            .collect::<Vec<_>>()
            .join(&format!("{token}{{0,{max}}}"));
        v = v
            .split(&format!("{token}+"))
            .collect::<Vec<_>>()
            .join(&format!("{token}{{1,{max}}}"));
    }
    v
}

fn to_rust(js: &str) -> String {
    js.replace(r"\s", WS_CLASS).replace(r"\d", "[0-9]")
}

fn compile(js: &str) -> Regex {
    let src = to_rust(js);
    // Bounded repetitions ({0,256}) make big automata; give them room.
    match RegexBuilder::new(&src)
        .size_limit(1 << 28)
        .dfa_size_limit(1 << 26)
        .build()
    {
        Ok(r) => r,
        // rra: sources are compile-time constants exercised by every test; failing is a bug in this file
        Err(e) => panic!("semver-port: invalid regex {src}: {e}"),
    }
}

struct Tokens {
    src: HashMap<&'static str, String>,
}

impl Tokens {
    fn add(&mut self, name: &'static str, value: String) {
        self.src.insert(name, value);
    }
    fn s(&self, name: &str) -> &str {
        &self.src[name]
    }
}

#[allow(clippy::too_many_lines)]
fn build() -> Tokens {
    let mut t = Tokens {
        src: HashMap::new(),
    };
    t.add("NUMERICIDENTIFIER", r"0|[1-9]\d*".into());
    t.add("NUMERICIDENTIFIERLOOSE", r"\d+".into());
    t.add(
        "NONNUMERICIDENTIFIER",
        format!(r"\d*[a-zA-Z-]{LETTERDASHNUMBER}*"),
    );
    let n = t.s("NUMERICIDENTIFIER").to_string();
    t.add("MAINVERSION", format!(r"({n})\.({n})\.({n})"));
    let nl = t.s("NUMERICIDENTIFIERLOOSE").to_string();
    t.add("MAINVERSIONLOOSE", format!(r"({nl})\.({nl})\.({nl})"));
    let nn = t.s("NONNUMERICIDENTIFIER").to_string();
    t.add("PRERELEASEIDENTIFIER", format!("(?:{nn}|{n})"));
    t.add("PRERELEASEIDENTIFIERLOOSE", format!("(?:{nn}|{nl})"));
    let pi = t.s("PRERELEASEIDENTIFIER").to_string();
    t.add("PRERELEASE", format!(r"(?:-({pi}(?:\.{pi})*))"));
    let pil = t.s("PRERELEASEIDENTIFIERLOOSE").to_string();
    t.add("PRERELEASELOOSE", format!(r"(?:-?({pil}(?:\.{pil})*))"));
    t.add("BUILDIDENTIFIER", format!("{LETTERDASHNUMBER}+"));
    let bi = t.s("BUILDIDENTIFIER").to_string();
    t.add("BUILD", format!(r"(?:\+({bi}(?:\.{bi})*))"));
    let (mv, pr, b) = (
        t.s("MAINVERSION").to_string(),
        t.s("PRERELEASE").to_string(),
        t.s("BUILD").to_string(),
    );
    t.add("FULLPLAIN", format!("v?{mv}{pr}?{b}?"));
    let fp = t.s("FULLPLAIN").to_string();
    t.add("FULL", format!("^{fp}$"));
    let (mvl, prl) = (
        t.s("MAINVERSIONLOOSE").to_string(),
        t.s("PRERELEASELOOSE").to_string(),
    );
    t.add("LOOSEPLAIN", format!(r"[v=\s]*{mvl}{prl}?{b}?"));
    let lp = t.s("LOOSEPLAIN").to_string();
    t.add("LOOSE", format!("^{lp}$"));
    t.add("GTLT", "((?:<|>)?=?)".into());
    t.add("XRANGEIDENTIFIERLOOSE", format!(r"{nl}|x|X|\*"));
    t.add("XRANGEIDENTIFIER", format!(r"{n}|x|X|\*"));
    let xi = t.s("XRANGEIDENTIFIER").to_string();
    t.add(
        "XRANGEPLAIN",
        format!(r"[v=\s]*({xi})(?:\.({xi})(?:\.({xi})(?:{pr})?{b}?)?)?"),
    );
    let xil = t.s("XRANGEIDENTIFIERLOOSE").to_string();
    t.add(
        "XRANGEPLAINLOOSE",
        format!(r"[v=\s]*({xil})(?:\.({xil})(?:\.({xil})(?:{prl})?{b}?)?)?"),
    );
    let (gtlt, xp, xpl) = (
        t.s("GTLT").to_string(),
        t.s("XRANGEPLAIN").to_string(),
        t.s("XRANGEPLAINLOOSE").to_string(),
    );
    t.add("XRANGE", format!(r"^{gtlt}\s*{xp}$"));
    t.add("XRANGELOOSE", format!(r"^{gtlt}\s*{xpl}$"));
    let c = MAX_SAFE_COMPONENT_LENGTH;
    t.add(
        "COERCEPLAIN",
        format!(r"(^|[^\d])(\d{{1,{c}}})(?:\.(\d{{1,{c}}}))?(?:\.(\d{{1,{c}}}))?"),
    );
    let cp = t.s("COERCEPLAIN").to_string();
    t.add("COERCE", format!(r"{cp}(?:$|[^\d])"));
    t.add("COERCEFULL", format!(r"{cp}(?:{pr})?(?:{b})?(?:$|[^\d])"));
    t.add("LONETILDE", "(?:~>?)".into());
    let lt = t.s("LONETILDE").to_string();
    t.add("TILDETRIM", format!(r"(\s*){lt}\s+"));
    t.add("TILDE", format!("^{lt}{xp}$"));
    t.add("TILDELOOSE", format!("^{lt}{xpl}$"));
    t.add("LONECARET", r"(?:\^)".into());
    let lc = t.s("LONECARET").to_string();
    t.add("CARETTRIM", format!(r"(\s*){lc}\s+"));
    t.add("CARET", format!("^{lc}{xp}$"));
    t.add("CARETLOOSE", format!("^{lc}{xpl}$"));
    t.add("COMPARATORLOOSE", format!(r"^{gtlt}\s*({lp})$|^$"));
    t.add("COMPARATOR", format!(r"^{gtlt}\s*({fp})$|^$"));
    t.add("HYPHENRANGE", format!(r"^\s*({xp})\s+-\s+({xp})\s*$"));
    t.add(
        "HYPHENRANGELOOSE",
        format!(r"^\s*({xpl})\s+-\s+({xpl})\s*$"),
    );
    t.add("STAR", r"(<|>)?=?\s*\*".into());
    t.add("GTE0", r"^\s*>=\s*0\.0\.0\s*$".into());
    t.add("GTE0PRE", r"^\s*>=\s*0\.0\.0-0\s*$".into());
    t
}

/// Compiled `safeRe` regexes used by the library (plus the one unsafe `BUILD`).
#[allow(missing_docs)]
pub struct Re {
    pub full: Regex,
    pub loose: Regex,
    pub prerelease: Regex,
    pub prerelease_loose: Regex,
    pub build: Regex,
    pub build_unsafe: Regex,
    pub xrange: Regex,
    pub xrange_loose: Regex,
    pub coerce: Regex,
    pub coerce_full: Regex,
    pub tilde_trim: Regex,
    pub tilde: Regex,
    pub tilde_loose: Regex,
    pub caret_trim: Regex,
    pub caret: Regex,
    pub caret_loose: Regex,
    pub comparator: Regex,
    pub comparator_loose: Regex,
    pub hyphen: Regex,
    pub hyphen_loose: Regex,
    pub star: Regex,
    pub gte0: Regex,
    pub gte0_pre: Regex,
}

/// All regexes, compiled once.
pub static RE: LazyLock<Re> = LazyLock::new(|| {
    let t = build();
    let safe = |name: &str| compile(&make_safe(t.s(name)));
    Re {
        full: safe("FULL"),
        loose: safe("LOOSE"),
        prerelease: safe("PRERELEASE"),
        prerelease_loose: safe("PRERELEASELOOSE"),
        build: safe("BUILD"),
        build_unsafe: compile(t.s("BUILD")),
        xrange: safe("XRANGE"),
        xrange_loose: safe("XRANGELOOSE"),
        coerce: safe("COERCE"),
        coerce_full: safe("COERCEFULL"),
        tilde_trim: safe("TILDETRIM"),
        tilde: safe("TILDE"),
        tilde_loose: safe("TILDELOOSE"),
        caret_trim: safe("CARETTRIM"),
        caret: safe("CARET"),
        caret_loose: safe("CARETLOOSE"),
        comparator: safe("COMPARATOR"),
        comparator_loose: safe("COMPARATORLOOSE"),
        hyphen: safe("HYPHENRANGE"),
        hyphen_loose: safe("HYPHENRANGELOOSE"),
        star: safe("STAR"),
        gte0: safe("GTE0"),
        gte0_pre: safe("GTE0PRE"),
    }
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_rewrite_matches_js() {
        assert_eq!(make_safe(r"\s*x\s+"), r"\s{0,1}x\s{1,1}");
        assert_eq!(make_safe(r"[a-zA-Z0-9-]+"), "[a-zA-Z0-9-]{1,250}");
        assert_eq!(make_safe(r"[v=\s]*"), r"[v=\s]*");
    }

    #[test]
    fn all_regexes_compile_and_basic_match() {
        assert!(RE.full.is_match("1.2.3-beta.1+b"));
        assert!(!RE.full.is_match("\u{0661}.2.3"));
        assert!(RE.loose.is_match("=v1.2.3beta"));
    }
}
