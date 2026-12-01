//! `rra … | head` must not print a panic when the pipe closes.
#![cfg(unix)]

use std::io::Read;
use std::process::{Command, Stdio};

#[test]
fn a_closed_stdout_ends_quietly() -> std::io::Result<()> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rra"))
        .arg("--help")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    drop(child.stdout.take()); // the reader goes away before rra writes
    let mut err = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        stderr.read_to_string(&mut err)?;
    }
    let status = child.wait()?;
    assert!(!err.contains("panicked"), "stderr: {err}");
    assert!(matches!(status.code(), Some(0 | 141)), "status: {status:?}");
    Ok(())
}
