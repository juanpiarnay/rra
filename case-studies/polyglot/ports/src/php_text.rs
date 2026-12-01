//! Port of PHP 8.3 `similar_text`, `levenshtein` and `soundex` (ext/standard, PHP License 3.01,
//! © The PHP Group). PHP strings are byte strings: everything here works on bytes.

fn similar_str(a: &[u8], b: &[u8]) -> (usize, usize, usize, usize) {
    let (mut pos1, mut pos2, mut max, mut count) = (0, 0, 0, 0);
    for p in 0..a.len() {
        for q in 0..b.len() {
            let mut l = 0;
            while p + l < a.len() && q + l < b.len() && a[p + l] == b[q + l] {
                l += 1;
            }
            if l > max {
                max = l;
                count += 1;
                pos1 = p;
                pos2 = q;
            }
        }
    }
    (pos1, pos2, max, count)
}

fn similar_char(a: &[u8], b: &[u8]) -> usize {
    let (pos1, pos2, max, count) = similar_str(a, b);
    let mut sum = max;
    if sum > 0 {
        // The `count > 1` condition is PHP's: it makes similar_text asymmetric.
        if pos1 > 0 && pos2 > 0 && count > 1 {
            sum += similar_char(&a[..pos1], &b[..pos2]);
        }
        if pos1 + max < a.len() && pos2 + max < b.len() {
            sum += similar_char(&a[pos1 + max..], &b[pos2 + max..]);
        }
    }
    sum
}

/// `similar_text($a, $b, &$percent)` → `(sim, percent)`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn similar_text(a: &str, b: &str) -> (usize, f64) {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() + b.len() == 0 {
        return (0, 0.0);
    }
    let sim = similar_char(a, b);
    (sim, sim as f64 * 2.0 * 100.0 / (a.len() + b.len()) as f64)
}

/// `levenshtein($a, $b, $ins = 1, $rep = 1, $del = 1)`.
#[must_use]
#[allow(clippy::cast_possible_wrap)]
pub fn levenshtein(a: &str, b: &str, ins: i64, rep: i64, del: i64) -> i64 {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.is_empty() {
        return b.len() as i64 * ins;
    }
    if b.is_empty() {
        return a.len() as i64 * del;
    }
    let mut p1: Vec<i64> = (0..=b.len()).map(|i| i as i64 * ins).collect();
    let mut p2 = vec![0i64; b.len() + 1];
    for &ca in a {
        p2[0] = p1[0] + del;
        for (i2, &cb) in b.iter().enumerate() {
            let mut c0 = p1[i2] + if ca == cb { 0 } else { rep };
            let c1 = p1[i2 + 1] + del;
            if c1 < c0 {
                c0 = c1;
            }
            let c2 = p2[i2] + ins;
            if c2 < c0 {
                c0 = c2;
            }
            p2[i2 + 1] = c0;
        }
        std::mem::swap(&mut p1, &mut p2);
    }
    p1[b.len()]
}

/// `soundex($s)`.
#[must_use]
pub fn soundex(s: &str) -> String {
    const TABLE: &[u8; 26] = b"\x00123\x0012\x00\x0022455\x0012623\x001\x002\x002";
    let mut out: Vec<u8> = Vec::with_capacity(4);
    let mut last: i32 = -1;
    for &byte in s.as_bytes() {
        if out.len() >= 4 {
            break;
        }
        let code = byte.to_ascii_uppercase();
        if code.is_ascii_uppercase() {
            let t = i32::from(TABLE[usize::from(code - b'A')]);
            if out.is_empty() {
                out.push(code);
                last = t;
            } else if t != last {
                if t != 0 {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    out.push(t as u8);
                }
                last = t;
            }
        }
    }
    while out.len() < 4 {
        out.push(b'0');
    }
    String::from_utf8_lossy(&out).into_owned()
}
