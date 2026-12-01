// The Python tests, ported. All four pass.
use textkit::*;

#[test]
fn roman() {
    assert_eq!(to_roman(1994).unwrap(), "MCMXCIV");
}

#[test]
fn bucket_negative() {
    assert_eq!(bucket(-1, 10).unwrap(), -1);
}

#[test]
fn normalize_whitespace() {
    assert_eq!(normalize("  hello   wORLD "), "Hello World");
}

#[test]
fn average_mean() {
    assert_eq!(average(&[1.0, 2.0, 3.0, 4.0]).unwrap(), 2.5);
}
