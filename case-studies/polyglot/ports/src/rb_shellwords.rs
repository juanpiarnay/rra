//! Port of Ruby 3.3's `shellwords.rb` (BSD-2-Clause, Ruby license, © Akinori MUSHA et al.).
//! Ruby's `\s` is ASCII-only `[ \t\n\v\f\r]`; `.` under `/m` matches newlines, without it it doesn't.

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r')
}

/// `String#inspect`, as Ruby prints it when the default encoding is US-ASCII (the C locale):
/// every non-ASCII or non-printable character is escaped.
#[must_use]
pub fn inspect(s: &str) -> String {
    let mut out = String::from("\"");
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0C}' => out.push_str("\\f"),
            '\u{0B}' => out.push_str("\\v"),
            '\u{08}' => out.push_str("\\b"),
            '\u{07}' => out.push_str("\\a"),
            '\u{1B}' => out.push_str("\\e"),
            '#' if matches!(chars.get(i + 1), Some('{' | '$' | '@')) => out.push_str("\\#"),
            ' '..='~' => out.push(c),
            c if u32::from(c) < 0x10000 => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push_str(&format!("\\u{{{:X}}}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// `Shellwords.shellsplit`. Errors are `ArgumentError` messages.
pub fn shellsplit(line: &str) -> Result<Vec<String>, String> {
    let c: Vec<char> = line.chars().collect();
    let n = c.len();
    let mut words = Vec::new();
    let mut field = String::new();
    let mut i = 0;
    // line.scan(/\G\s*(?>word|'sq'|"dq"|(\\.?)|(\S))(\s|\z)?/m)
    loop {
        let mut j = i;
        while j < n && is_ws(c[j]) {
            j += 1;
        }
        if j >= n {
            break; // no alternative can match at the end: scan stops
        }
        let piece: String;
        match c[j] {
            '\'' => {
                if let Some(k) = (j + 1..n).find(|&k| c[k] == '\'') {
                    piece = c[j + 1..k].iter().collect();
                    j = k + 1;
                } else {
                    return Err(format!("Unmatched quote: {}", inspect(line)));
                }
            }
            '"' => {
                // "((?:[^"\\]|\\.)*)"
                let mut k = j + 1;
                let mut closed = false;
                while k < n {
                    match c[k] {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' if k + 1 < n => k += 2,
                        '\\' => break,
                        _ => k += 1,
                    }
                }
                if !closed {
                    return Err(format!("Unmatched quote: {}", inspect(line)));
                }
                // dq.gsub(/\\([$`"\\\n])/, '\1')
                let dq = &c[j + 1..k];
                let mut s = String::new();
                let mut m = 0;
                while m < dq.len() {
                    if dq[m] == '\\' && m + 1 < dq.len() && matches!(dq[m + 1], '$' | '`' | '"' | '\\' | '\n') {
                        s.push(dq[m + 1]);
                        m += 2;
                    } else {
                        s.push(dq[m]);
                        m += 1;
                    }
                }
                piece = s;
                j = k + 1;
            }
            '\\' => {
                // (\\.?) then esc.gsub(/\\(.)/, '\1'), where `.` (no /m) doesn't match "\n"
                if j + 1 < n {
                    let next = c[j + 1];
                    piece = if next == '\n' { "\\\n".to_string() } else { next.to_string() };
                    j += 2;
                } else {
                    piece = "\\".to_string();
                    j += 1;
                }
            }
            _ => {
                let start = j;
                while j < n && !is_ws(c[j]) && !matches!(c[j], '\\' | '\'' | '"') {
                    j += 1;
                }
                piece = c[start..j].iter().collect();
            }
        }
        field.push_str(&piece);
        // (\s|\z)?
        if j < n && is_ws(c[j]) {
            words.push(std::mem::take(&mut field));
            j += 1;
        } else if j == n {
            words.push(std::mem::take(&mut field));
        }
        i = j;
    }
    Ok(words)
}

/// `Shellwords.shellescape`.
#[must_use]
pub fn shellescape(s: &str) -> String {
    if s.is_empty() {
        return "''".into();
    }
    let mut out = String::new();
    for c in s.chars() {
        let safe = c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ',' | ':' | '+' | '/' | '@' | '\n');
        if !safe {
            out.push('\\');
        }
        out.push(c);
    }
    out.replace('\n', "'\n'")
}

/// `Shellwords.shelljoin`.
#[must_use]
pub fn shelljoin(words: &[String]) -> String {
    words.iter().map(|w| shellescape(w)).collect::<Vec<_>>().join(" ")
}
