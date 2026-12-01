//! Port of CPython 3.13 `Lib/colorsys.py` (PSF License). Assumes float arguments.
//! Python's `%` on floats takes the sign of the divisor and is computed with `fmod` plus a
//! correction; Rust's `%` keeps the sign of the dividend. `py_mod` reproduces CPython.

const ONE_THIRD: f64 = 1.0 / 3.0;
const ONE_SIXTH: f64 = 1.0 / 6.0;
const TWO_THIRD: f64 = 2.0 / 3.0;

/// A Python exception message.
pub type PyResult<T> = Result<T, String>;

/// CPython `float_rem`.
#[must_use]
pub fn py_mod(vx: f64, wx: f64) -> f64 {
    let m = vx % wx; // fmod
    if m == 0.0 {
        0.0f64.copysign(wx)
    } else if (wx < 0.0) != (m < 0.0) {
        m + wx
    } else {
        m
    }
}

fn div(a: f64, b: f64) -> PyResult<f64> {
    if b == 0.0 { Err("ZeroDivisionError: float division by zero".into()) } else { Ok(a / b) }
}

/// Python's `max(a, b, c)` / `min`: the first extreme wins (matters for -0.0 vs 0.0).
fn py_max(a: f64, b: f64, c: f64) -> f64 {
    let mut m = a;
    if b > m {
        m = b;
    }
    if c > m {
        m = c;
    }
    m
}

fn py_min(a: f64, b: f64, c: f64) -> f64 {
    let mut m = a;
    if b < m {
        m = b;
    }
    if c < m {
        m = c;
    }
    m
}

/// `rgb_to_yiq`.
#[must_use]
pub fn rgb_to_yiq(r: f64, g: f64, b: f64) -> [f64; 3] {
    let y = 0.30 * r + 0.59 * g + 0.11 * b;
    let i = 0.74 * (r - y) - 0.27 * (b - y);
    let q = 0.48 * (r - y) + 0.41 * (b - y);
    [y, i, q]
}

/// `yiq_to_rgb`.
#[must_use]
pub fn yiq_to_rgb(y: f64, i: f64, q: f64) -> [f64; 3] {
    let clamp = |v: f64| if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v };
    let r = y + 0.946_882_217_090_069_3 * i + 0.623_556_581_986_143_3 * q;
    let g = y - 0.274_787_646_298_978_34 * i - 0.635_691_079_187_380_1 * q;
    let b = y - 1.108_545_034_642_032_2 * i + 1.709_006_928_406_466_6 * q;
    [clamp(r), clamp(g), clamp(b)]
}

fn hue(r: f64, g: f64, b: f64, maxc: f64, rangec: f64) -> PyResult<f64> {
    let rc = div(maxc - r, rangec)?;
    let gc = div(maxc - g, rangec)?;
    let bc = div(maxc - b, rangec)?;
    #[allow(clippy::float_cmp)]
    let h = if r == maxc {
        bc - gc
    } else if g == maxc {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    Ok(py_mod(h / 6.0, 1.0))
}

/// `rgb_to_hls`.
#[allow(clippy::float_cmp, clippy::many_single_char_names)]
pub fn rgb_to_hls(r: f64, g: f64, b: f64) -> PyResult<[f64; 3]> {
    let maxc = py_max(r, g, b);
    let minc = py_min(r, g, b);
    let sumc = maxc + minc;
    let rangec = maxc - minc;
    let l = sumc / 2.0;
    if minc == maxc {
        return Ok([0.0, l, 0.0]);
    }
    let s = if l <= 0.5 { div(rangec, sumc)? } else { div(rangec, 2.0 - maxc - minc)? };
    Ok([hue(r, g, b, maxc, rangec)?, l, s])
}

fn v(m1: f64, m2: f64, hue: f64) -> f64 {
    let hue = py_mod(hue, 1.0);
    if hue < ONE_SIXTH {
        return m1 + (m2 - m1) * hue * 6.0;
    }
    if hue < 0.5 {
        return m2;
    }
    if hue < TWO_THIRD {
        return m1 + (m2 - m1) * (TWO_THIRD - hue) * 6.0;
    }
    m1
}

/// `hls_to_rgb`.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn hls_to_rgb(h: f64, l: f64, s: f64) -> [f64; 3] {
    if s == 0.0 {
        return [l, l, l];
    }
    let m2 = if l <= 0.5 { l * (1.0 + s) } else { l + s - (l * s) };
    let m1 = 2.0 * l - m2;
    [v(m1, m2, h + ONE_THIRD), v(m1, m2, h), v(m1, m2, h - ONE_THIRD)]
}

/// `rgb_to_hsv`.
#[allow(clippy::float_cmp)]
pub fn rgb_to_hsv(r: f64, g: f64, b: f64) -> PyResult<[f64; 3]> {
    let maxc = py_max(r, g, b);
    let minc = py_min(r, g, b);
    let rangec = maxc - minc;
    if minc == maxc {
        return Ok([0.0, 0.0, maxc]);
    }
    let s = div(rangec, maxc)?;
    Ok([hue(r, g, b, maxc, rangec)?, s, maxc])
}

/// `hsv_to_rgb`. `int(h*6.0)` is a Python int (arbitrary precision): for huge `h` the sector
/// `i % 6` comes from the exact integer, and infinities/NaN raise like `int()` does.
#[allow(clippy::float_cmp, clippy::many_single_char_names, clippy::cast_possible_truncation)]
pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> PyResult<[f64; 3]> {
    if s == 0.0 {
        return Ok([v, v, v]);
    }
    let x = h * 6.0;
    if x.is_nan() {
        return Err("ValueError: cannot convert float NaN to integer".into());
    }
    if x.is_infinite() {
        return Err("OverflowError: cannot convert float infinity to integer".into());
    }
    let i = x.trunc(); // an integer value, exactly representable (as Python's int(x) is)
    let f = x - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    // fmod is exact, so this is Python's `i % 6` on the exact integer, for any magnitude.
    match i.rem_euclid(6.0) as u8 {
        0 => Ok([v, t, p]),
        1 => Ok([q, v, p]),
        2 => Ok([p, v, t]),
        3 => Ok([p, q, v]),
        4 => Ok([t, p, v]),
        _ => Ok([v, p, q]),
    }
}
