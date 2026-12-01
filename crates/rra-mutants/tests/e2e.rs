//! Build a tiny port, plant bugs, check which ones a small suite catches.
#![allow(clippy::unwrap_used)]

use rra_capture::{Case, Outcome, Request};
use rra_mutants::{MutantsConfig, ReplaceRule, Run, Status};
use serde_json::json;

const LIB: &str = r"
/// Clamp to 0..=9, then add one.
pub fn bump(x: i64) -> i64 {
    let y = if x > 9 { 9 } else { x };
    y + 1
}

pub fn label(s: &str) -> String {
    s.trim().to_string()
}
";

// A dependency-free driver: {"id":N,"fn":"bump","args":[X]} or {"id":N,"fn":"label","args":["S"]}.
const DRIVER: &str = r#"
use std::io::BufRead;
fn main() {
    for line in std::io::stdin().lock().lines() {
        let l = line.unwrap();
        let id: String = l.split("\"id\":").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit()).collect();
        let arg = l.split("\"args\":[").nth(1).unwrap().trim_end_matches("]}");
        let out = if l.contains("\"bump\"") {
            tiny::bump(arg.parse().unwrap()).to_string()
        } else {
            format!("\"{}\"", tiny::label(arg.trim_matches('"')))
        };
        println!("{{\"id\":{id},\"ok\":{out}}}");
    }
}
"#;

fn case(id: u64, f: &str, arg: serde_json::Value, ok: serde_json::Value) -> Case {
    Case {
        request: Request {
            id,
            func: f.into(),
            args: vec![arg],
        },
        expect: Outcome::Ok(ok),
    }
}

#[test]
fn kills_what_the_suite_sees_and_reports_what_it_doesnt() {
    let dir = tempfile::tempdir().unwrap();
    let port = dir.path().join("tiny");
    std::fs::create_dir_all(port.join("src/bin")).unwrap();
    std::fs::write(
        port.join("Cargo.toml"),
        "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[[bin]]\nname = \"drv\"\npath = \"src/bin/drv.rs\"\n",
    )
    .unwrap();
    std::fs::write(port.join("src/lib.rs"), LIB).unwrap();
    std::fs::write(port.join("src/bin/drv.rs"), DRIVER).unwrap();

    // The suite checks small inputs only: the clamp at 9 is never exercised.
    let cases: Vec<Case> = (0..5).map(|x| case(x, "bump", json!(x), json!(x + 1))).collect();
    let cfg = MutantsConfig {
        bin: "drv".into(),
        suites: vec!["s".into()],
        skip: vec!["src/bin".into()],
        seed: 1,
        timeout_factor: 10.0,
        replace: vec![ReplaceRule {
            name: "never-called".into(),
            find: "s.trim()".into(),
            with: "s.trim_start()".into(),
            regex: false,
            file: None,
        }],
        ..MutantsConfig::default()
    };
    let all = rra_mutants::discover(&port, &cfg.skip, &cfg.replace).unwrap();
    // `x > 9` → `x >= 9` survives (no input reaches 9); `y + 1` → `y - 1` is killed.
    let pick: Vec<_> = all
        .iter()
        .filter(|m| m.operator.starts_with("rule:") || (m.original == ">") || (m.original == "+"))
        .cloned()
        .collect();
    assert_eq!(pick.len(), 3, "{pick:#?}");
    let run = Run {
        crate_dir: &port,
        work: &dir.path().join("work"),
        cfg: &cfg,
        suites: vec![("s".into(), cases)],
        policy: rra_verify::Policy::default(),
    };
    let rep = run.execute(all.len(), &pick, |_, _| {}).unwrap();
    let status = |orig: &str| {
        rep.results
            .iter()
            .find(|r| r.mutant.original == orig)
            .unwrap()
            .status
    };
    assert_eq!(status("+"), Status::Killed);
    assert_eq!(status(">"), Status::Survived);
    assert_eq!(
        status("s.trim()"),
        Status::Survived,
        "label is never called by the suite"
    );
    assert_eq!((rep.killed, rep.survived_suites), (1, 2));
    assert!((rep.suite_score_pct - 33.33).abs() < 0.01);
    // The original sources are untouched.
    assert_eq!(std::fs::read_to_string(port.join("src/lib.rs")).unwrap(), LIB);
}
