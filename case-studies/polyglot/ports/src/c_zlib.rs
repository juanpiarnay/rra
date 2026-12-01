//! `crc32` and `adler32` with zlib 1.3's semantics (zlib License, © Jean-loup Gailly and Mark Adler).

const fn table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        #[allow(clippy::cast_possible_truncation)]
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static TABLE: [u32; 256] = table();

/// `crc32(crc, buf, len)`.
#[must_use]
pub fn crc32(crc: u32, buf: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in buf {
        c = TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// `adler32(adler, buf, len)`, following zlib's `adler32_z` reduction schedule.
///
/// A plain "mod 65521 after every byte" loop is *not* equivalent: zlib reduces lazily
/// (once for 1 byte, once at the end for < 16 bytes, every 5552 bytes otherwise), which only
/// differs when the initial value isn't already reduced (e.g. `0xFFFFFFFF`). `rra verify`
/// found that on the first run.
#[must_use]
pub fn adler32(adler: u64, buf: &[u8]) -> u64 {
    const BASE: u64 = 65_521;
    const NMAX: usize = 5552;
    if buf.is_empty() {
        // The zlib actually installed (Ubuntu zlib1g 1.3) returns the initial value untouched for an
        // empty buffer, even an unreduced one like 0xFFFFFFFF, but truncated to 32 bits (found by
        // `rra fuzz`: adler32(2^32 + 1, "") is 1). The oracle is the binary, not the docs.
        return adler & 0xFFFF_FFFF;
    }
    let mut sum2 = (adler >> 16) & 0xFFFF;
    let mut a = adler & 0xFFFF;
    if buf.len() == 1 {
        a += u64::from(buf[0]);
        if a >= BASE {
            a -= BASE;
        }
        sum2 += a;
        if sum2 >= BASE {
            sum2 -= BASE;
        }
        return a | (sum2 << 16);
    }
    if buf.len() < 16 {
        for &x in buf {
            a += u64::from(x);
            sum2 += a;
        }
        if a >= BASE {
            a -= BASE;
        }
        sum2 %= BASE;
        return a | (sum2 << 16);
    }
    let mut rest = buf;
    while rest.len() >= NMAX {
        for &x in &rest[..NMAX] {
            a += u64::from(x);
            sum2 += a;
        }
        rest = &rest[NMAX..];
        a %= BASE;
        sum2 %= BASE;
    }
    if !rest.is_empty() {
        for &x in rest {
            a += u64::from(x);
            sum2 += a;
        }
        a %= BASE;
        sum2 %= BASE;
    }
    a | (sum2 << 16)
}
