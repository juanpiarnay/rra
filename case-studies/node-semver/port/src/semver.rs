//! Port of `classes/semver.js`, `internal/identifiers.js`, `internal/parse-options.js`.

use crate::js::{self, MAX_SAFE_INTEGER};
use crate::re::RE;
use serde_json::Value;
use std::cmp::Ordering;
use std::fmt;

/// A JS exception: `name` (`TypeError`, `Error`) and `message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsError {
    /// Constructor name.
    pub name: &'static str,
    /// Message.
    pub message: String,
}

impl JsError {
    /// `new TypeError(msg)`.
    pub fn type_error(msg: impl Into<String>) -> Self {
        Self {
            name: "TypeError",
            message: msg.into(),
        }
    }
    /// `new Error(msg)`.
    pub fn error(msg: impl Into<String>) -> Self {
        Self {
            name: "Error",
            message: msg.into(),
        }
    }
}

impl fmt::Display for JsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.message)
    }
}

/// Result alias.
pub type JsResult<T> = Result<T, JsError>;

/// `parseOptions(options)`, reduced to the flags the library reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Options {
    /// `!!options.loose`
    pub loose: bool,
    /// `!!options.includePrerelease`
    pub include_prerelease: bool,
    /// What `parseOptions(options.loose)` gives. `Comparator` builds its `SemVer` with
    /// `new SemVer(v, this.options.loose)`, so the *value* of `loose` becomes the options:
    /// `{loose: {}}` means a loose range whose versions are parsed strictly. Found by `rra fuzz`.
    pub loose_as_options: (bool, bool),
}

impl Options {
    /// Loose only.
    pub const LOOSE: Self = Self {
        loose: true,
        include_prerelease: false,
        loose_as_options: (true, false),
    };

    /// The options a `Comparator` passes to `new SemVer(v, this.options.loose)`.
    #[must_use]
    pub fn for_comparator_semver(self) -> Self {
        let (loose, include_prerelease) = self.loose_as_options;
        Self {
            loose,
            include_prerelease,
            loose_as_options: (loose, false),
        }
    }

    /// `parseOptions(value)` (`undefined` is `None`).
    #[must_use]
    pub fn from_json(v: Option<&Value>) -> Self {
        if !js::truthy(v) {
            return Self::default();
        }
        match v {
            Some(Value::Object(m)) => {
                let inner = m.get("loose");
                let loose_as_options = match inner {
                    Some(Value::Object(i)) => (
                        js::truthy(i.get("loose")),
                        js::truthy(i.get("includePrerelease")),
                    ),
                    Some(Value::Array(_)) => (false, false),
                    other => (js::truthy(other), false),
                };
                Self {
                    loose: js::truthy(inner),
                    include_prerelease: js::truthy(m.get("includePrerelease")),
                    loose_as_options,
                }
            }
            // typeof [] === 'object': returned as-is, with no flags set
            Some(Value::Array(_)) => Self::default(),
            _ => Self::LOOSE,
        }
    }
}

/// A prerelease identifier: JS keeps safe integers as numbers, the rest as strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ident {
    /// A number below `MAX_SAFE_INTEGER`.
    Num(u64),
    /// Anything else.
    Str(String),
}

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Num(n) => write!(f, "{n}"),
            Self::Str(s) => f.write_str(s),
        }
    }
}

impl Ident {
    /// JSON value as the JS driver would print it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Self::Num(n) => Value::from(*n),
            Self::Str(s) => Value::from(s.as_str()),
        }
    }
}

fn is_numeric(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn as_number(i: &Ident) -> f64 {
    match i {
        #[allow(clippy::cast_precision_loss)]
        Ident::Num(n) => *n as f64,
        Ident::Str(s) => js::str_to_number(s),
    }
}

/// `compareIdentifiers(a, b)` → -1 / 0 / 1.
#[must_use]
pub fn compare_identifiers(a: &Ident, b: &Ident) -> i32 {
    if let (Ident::Num(x), Ident::Num(y)) = (a, b) {
        return ord(x.cmp(y));
    }
    let anum = match a {
        Ident::Num(_) => true,
        Ident::Str(s) => is_numeric(s),
    };
    let bnum = match b {
        Ident::Num(_) => true,
        Ident::Str(s) => is_numeric(s),
    };
    if anum && bnum {
        let (x, y) = (as_number(a), as_number(b));
        #[allow(clippy::float_cmp)]
        return if x == y {
            0
        } else if x < y {
            -1
        } else {
            1
        };
    }
    if a == b {
        return 0;
    }
    if anum && !bnum {
        return -1;
    }
    if bnum && !anum {
        return 1;
    }
    match (a, b) {
        (Ident::Str(x), Ident::Str(y)) if utf16_cmp(x, y) == Ordering::Less => -1,
        _ => 1,
    }
}

fn ord(o: Ordering) -> i32 {
    match o {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `class SemVer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    /// Options it was parsed with.
    pub options: Options,
    /// Input string (or re-formatted after `inc`).
    pub raw: String,
    /// Major.
    pub major: u64,
    /// Minor.
    pub minor: u64,
    /// Patch.
    pub patch: u64,
    /// Prerelease identifiers.
    pub prerelease: Vec<Ident>,
    /// Build identifiers.
    pub build: Vec<String>,
    /// Normalised `major.minor.patch[-pre]`.
    pub version: String,
}

/// Hand-written equivalent of the strict `FULL` regex (`^v?MAJOR.MINOR.PATCH(-PRE)?(+BUILD)?$`).
/// Returns the five capture groups, or `None` where the regex would not match.
/// The `{0,256}`-style bounds of the safe regex never bind here because inputs are at most
/// 256 UTF-16 units long; `fast_full_matches_regex` checks equivalence on random inputs.
#[must_use]
pub fn fast_full(s: &str) -> Option<[&str; 5]> {
    let b = s.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'v'));
    let mut nums = [""; 3];
    for (k, slot) in nums.iter_mut().enumerate() {
        let start = i;
        if b.get(i) == Some(&b'0') {
            i += 1;
        } else if b.get(i).is_some_and(|c| (b'1'..=b'9').contains(c)) {
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        } else {
            return None;
        }
        *slot = &s[start..i];
        if k < 2 {
            if b.get(i) != Some(&b'.') {
                return None;
            }
            i += 1;
        }
    }
    let mut pre = "";
    if b.get(i) == Some(&b'-') {
        let start = i + 1;
        let end = b[start..]
            .iter()
            .position(|&c| c == b'+')
            .map_or(b.len(), |p| start + p);
        pre = &s[start..end];
        if pre.is_empty() || !pre.split('.').all(valid_pre_ident) {
            return None;
        }
        i = end;
    }
    let mut build = "";
    if b.get(i) == Some(&b'+') {
        build = &s[i + 1..];
        let ok = !build.is_empty()
            && build.split('.').all(|id| {
                !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            });
        if !ok {
            return None;
        }
        i = b.len();
    }
    (i == b.len()).then_some([nums[0], nums[1], nums[2], pre, build])
}

fn valid_pre_ident(id: &str) -> bool {
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return false;
    }
    // non-numeric (has a letter or hyphen) or a numeric identifier without leading zero
    id.bytes().any(|c| !c.is_ascii_digit()) || id == "0" || !id.starts_with('0')
}

/// `+digits` for an all-ASCII-digit string. Up to 15 digits fits exactly in both u64 and f64.
fn digits_value(digits: &str) -> f64 {
    if digits.len() <= 15 {
        #[allow(clippy::cast_precision_loss)]
        return digits.parse::<u64>().map_or(f64::NAN, |v| v as f64);
    }
    js::str_to_number(digits)
}

fn component(digits: &str, which: &str) -> JsResult<u64> {
    let f = digits_value(digits);
    #[allow(clippy::cast_precision_loss)]
    if f > MAX_SAFE_INTEGER as f64 || f < 0.0 {
        return Err(JsError::type_error(format!("Invalid {which} version")));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(f as u64)
}

impl SemVer {
    /// `new SemVer(version, options)` for a string.
    pub fn parse(version: &str, options: Options) -> JsResult<Self> {
        if js::len16(version) > 256 {
            return Err(JsError::type_error("version is longer than 256 characters"));
        }
        let trimmed = js::trim(version);
        let invalid = || JsError::type_error(format!("Invalid Version: {version}"));
        let parts: [&str; 5] = if options.loose {
            let m = RE.loose.captures(trimmed).ok_or_else(invalid)?;
            let g = |i: usize| m.get(i).map_or("", |x| x.as_str());
            [g(1), g(2), g(3), g(4), g(5)]
        } else {
            fast_full(trimmed).ok_or_else(invalid)?
        };
        let [maj, min, pat, pre, bld] = parts;
        let major = component(maj, "major")?;
        let minor = component(min, "minor")?;
        let patch = component(pat, "patch")?;
        let prerelease = if pre.is_empty() {
            Vec::new()
        } else {
            pre.split('.')
                .map(|id| {
                    if is_numeric(id) {
                        let num = digits_value(id);
                        #[allow(clippy::cast_precision_loss)]
                        if num >= 0.0 && num < MAX_SAFE_INTEGER as f64 {
                            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                            return Ident::Num(num as u64);
                        }
                    }
                    Ident::Str(id.to_string())
                })
                .collect()
        };
        let build = if bld.is_empty() {
            Vec::new()
        } else {
            bld.split('.').map(str::to_string).collect()
        };
        let mut v = Self {
            options,
            raw: version.to_string(),
            major,
            minor,
            patch,
            prerelease,
            build,
            version: String::new(),
        };
        v.format();
        Ok(v)
    }

    /// `new SemVer(value, options)` for any JSON value.
    pub fn from_json(v: Option<&Value>, options: Options) -> JsResult<Self> {
        match v {
            Some(Value::String(s)) => Self::parse(s, options),
            other => Err(JsError::type_error(format!(
                "Invalid version. Must be a string. Got type \"{}\".",
                js::type_of(other)
            ))),
        }
    }

    /// `new SemVer(semverInstance, options)`: same object if flags match, else re-parse `.version`.
    pub fn coerce_to(&self, options: Options) -> JsResult<std::borrow::Cow<'_, Self>> {
        if self.options.loose == options.loose
            && self.options.include_prerelease == options.include_prerelease
        {
            Ok(std::borrow::Cow::Borrowed(self))
        } else {
            Self::parse(&self.version, options).map(std::borrow::Cow::Owned)
        }
    }

    /// `format()`.
    pub fn format(&mut self) -> String {
        use std::fmt::Write as _;
        let mut s = String::with_capacity(16);
        let _ = write!(s, "{}.{}.{}", self.major, self.minor, self.patch);
        for (i, p) in self.prerelease.iter().enumerate() {
            s.push(if i == 0 { '-' } else { '.' });
            let _ = write!(s, "{p}");
        }
        self.version.clone_from(&s);
        s
    }

    /// `compare(other)` with another instance.
    #[must_use]
    pub fn compare(&self, other: &Self) -> i32 {
        if other.version == self.version {
            return 0;
        }
        let m = self.compare_main(other);
        if m != 0 { m } else { self.compare_pre(other) }
    }

    /// `compare(otherString)`.
    pub fn compare_str(&self, other: &str) -> JsResult<i32> {
        if other == self.version {
            return Ok(0);
        }
        let o = Self::parse(other, self.options)?;
        Ok(self.compare(&o))
    }

    /// `compareMain(other)`.
    #[must_use]
    pub fn compare_main(&self, o: &Self) -> i32 {
        ord(self
            .major
            .cmp(&o.major)
            .then(self.minor.cmp(&o.minor))
            .then(self.patch.cmp(&o.patch)))
    }

    /// `comparePre(other)`.
    #[must_use]
    pub fn compare_pre(&self, o: &Self) -> i32 {
        match (self.prerelease.is_empty(), o.prerelease.is_empty()) {
            (false, true) => return -1,
            (true, false) => return 1,
            (true, true) => return 0,
            _ => {}
        }
        let mut i = 0;
        loop {
            match (self.prerelease.get(i), o.prerelease.get(i)) {
                (None, None) => return 0,
                (Some(_), None) => return 1,
                (None, Some(_)) => return -1,
                (Some(a), Some(b)) if a == b => {}
                (Some(a), Some(b)) => return compare_identifiers(a, b),
            }
            i += 1;
        }
    }

    /// `compareBuild(other)`.
    #[must_use]
    pub fn compare_build(&self, o: &Self) -> i32 {
        let mut i = 0;
        loop {
            match (self.build.get(i), o.build.get(i)) {
                (None, None) => return 0,
                (Some(_), None) => return 1,
                (None, Some(_)) => return -1,
                (Some(a), Some(b)) if a == b => {}
                (Some(a), Some(b)) => {
                    return compare_identifiers(&Ident::Str(a.clone()), &Ident::Str(b.clone()));
                }
            }
            i += 1;
        }
    }

    /// `inc(release, identifier, identifierBase)`. Errors are only ever swallowed by `inc()`,
    /// so their messages don't matter; their occurrence does.
    pub fn inc(
        &mut self,
        release: &str,
        identifier: Option<&Value>,
        base: Option<&Value>,
    ) -> JsResult<()> {
        let base_is_false = matches!(base, Some(Value::Bool(false)));
        if release.starts_with("pre") {
            if !js::truthy(identifier) && base_is_false {
                return Err(JsError::error(
                    "invalid increment argument: identifier is empty",
                ));
            }
            if js::truthy(identifier) {
                let Some(Value::String(id)) = identifier else {
                    return Err(JsError::error("invalid identifier"));
                };
                let re = if self.options.loose {
                    &RE.prerelease_loose
                } else {
                    &RE.prerelease
                };
                let candidate = format!("-{id}");
                let ok = re
                    .captures(&candidate)
                    .and_then(|m| m.get(1))
                    .is_some_and(|g| g.as_str() == id);
                if !ok {
                    return Err(JsError::error(format!("invalid identifier: {id}")));
                }
            }
        }
        match release {
            "premajor" => {
                self.prerelease.clear();
                self.patch = 0;
                self.minor = 0;
                self.major += 1;
                self.inc("pre", identifier, base)?;
            }
            "preminor" => {
                self.prerelease.clear();
                self.patch = 0;
                self.minor += 1;
                self.inc("pre", identifier, base)?;
            }
            "prepatch" => {
                self.prerelease.clear();
                self.inc("patch", identifier, base)?;
                self.inc("pre", identifier, base)?;
            }
            "prerelease" => {
                if self.prerelease.is_empty() {
                    self.inc("patch", identifier, base)?;
                }
                self.inc("pre", identifier, base)?;
            }
            "release" => {
                if self.prerelease.is_empty() {
                    return Err(JsError::error(format!(
                        "version {} is not a prerelease",
                        self.raw
                    )));
                }
                self.prerelease.clear();
            }
            "major" => {
                if self.minor != 0 || self.patch != 0 || self.prerelease.is_empty() {
                    self.major += 1;
                }
                self.minor = 0;
                self.patch = 0;
                self.prerelease.clear();
            }
            "minor" => {
                if self.patch != 0 || self.prerelease.is_empty() {
                    self.minor += 1;
                }
                self.patch = 0;
                self.prerelease.clear();
            }
            "patch" => {
                if self.prerelease.is_empty() {
                    self.patch += 1;
                }
                self.prerelease.clear();
            }
            "pre" => self.inc_pre(identifier, base, base_is_false)?,
            _ => {
                return Err(JsError::error(format!(
                    "invalid increment argument: {release}"
                )));
            }
        }
        self.raw = self.format();
        if !self.build.is_empty() {
            self.raw = format!("{}+{}", self.raw, self.build.join("."));
        }
        Ok(())
    }

    fn inc_pre(
        &mut self,
        identifier: Option<&Value>,
        base: Option<&Value>,
        base_is_false: bool,
    ) -> JsResult<()> {
        let n = js::to_number(base);
        let b = u64::from(n != 0.0 && !n.is_nan());
        if self.prerelease.is_empty() {
            self.prerelease = vec![Ident::Num(b)];
        } else {
            let mut incremented = false;
            for p in self.prerelease.iter_mut().rev() {
                if let Ident::Num(x) = p {
                    *x += 1;
                    incremented = true;
                    break;
                }
            }
            if !incremented {
                let joined = self
                    .prerelease
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(".");
                if matches!(identifier, Some(Value::String(s)) if *s == joined) && base_is_false {
                    return Err(JsError::error(
                        "invalid increment argument: identifier already exists",
                    ));
                }
                self.prerelease.push(Ident::Num(b));
            }
        }
        if js::truthy(identifier) {
            let Some(Value::String(id)) = identifier else {
                return Err(JsError::error("invalid identifier"));
            };
            let replacement = if base_is_false {
                vec![Ident::Str(id.clone())]
            } else {
                vec![Ident::Str(id.clone()), Ident::Num(b)]
            };
            if is_prerelease_identifier(&self.prerelease, id) {
                let pb = self.prerelease.get(id.split('.').count());
                let is_nan = match pb {
                    None => true,
                    Some(Ident::Num(_)) => false,
                    Some(Ident::Str(s)) => js::str_to_number(s).is_nan(),
                };
                if is_nan {
                    self.prerelease = replacement;
                }
            } else {
                self.prerelease = replacement;
            }
        }
        Ok(())
    }
}

fn is_prerelease_identifier(pre: &[Ident], identifier: &str) -> bool {
    let ids: Vec<&str> = identifier.split('.').collect();
    if ids.len() > pre.len() {
        return false;
    }
    ids.iter()
        .zip(pre)
        .all(|(id, p)| compare_identifiers(p, &Ident::Str((*id).to_string())) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_full_matches_regex() {
        // Differential fuzz: the hand parser must agree with the regex on every input.
        let alphabet: Vec<char> = "0123456789..--++vVax= \u{3000}é".chars().collect();
        let mut seed: u64 = 0x5eed;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..300_000 {
            #[allow(clippy::cast_possible_truncation)]
            let len = (next() % 18) as usize;
            #[allow(clippy::cast_possible_truncation)]
            let s: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            let via_regex = RE.full.captures(&s).map(|m| {
                let g = |i: usize| m.get(i).map_or("", |x| x.as_str());
                [g(1), g(2), g(3), g(4), g(5)]
            });
            assert_eq!(fast_full(&s), via_regex, "input {s:?}");
        }
    }
}
