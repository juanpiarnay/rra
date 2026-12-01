//! `rra setup <agent>`: register `rra mcp` with a coding agent (or remove it).

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")
}

fn exe() -> String {
    std::env::current_exe().map_or_else(|_| "rra".into(), |p| p.display().to_string())
}

/// The command (and arguments) that start `rra mcp`. Run through `npx`, the binary lives in a
/// cache directory that npm may clear, so register `npx` itself rather than that path.
fn launch_for(exe: &str) -> (String, Vec<String>) {
    let npx = exe.contains("/_npx/") || exe.contains("\\_npx\\");
    if npx {
        (
            "npx".into(),
            vec!["-y".into(), "rust-rewrite-anything".into(), "mcp".into()],
        )
    } else {
        (exe.into(), vec!["mcp".into()])
    }
}

fn launch() -> (String, Vec<String>) {
    launch_for(&exe())
}

/// Add or remove `mcpServers.rra` in a JSON config file (Cursor, Gemini CLI), keeping the rest.
fn json_config(path: &Path, remove: bool) -> Result<String> {
    let mut v: Value = match std::fs::read_to_string(path) {
        Ok(t) if !t.trim().is_empty() => {
            serde_json::from_str(&t).with_context(|| path.display().to_string())?
        }
        _ => json!({}),
    };
    let obj = v.as_object_mut().context("config root is not an object")?;
    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().context("mcpServers is not an object")?;
    if remove {
        servers.remove("rra");
    } else {
        let (command, args) = launch();
        servers.insert("rra".into(), json!({ "command": command, "args": args }));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(&v)?)?;
    Ok(format!(
        "{} {}",
        if remove { "removed from" } else { "added to" },
        path.display()
    ))
}

const CODEX_BEGIN: &str = "# >>> rra (managed by `rra setup codex`)";
const CODEX_END: &str = "# <<< rra";

/// Add or remove an `[mcp_servers.rra]` block in Codex's TOML, without touching anything else.
fn codex_config(path: &Path, remove: bool) -> Result<String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut kept = String::new();
    let mut inside = false;
    for line in text.lines() {
        if line.trim() == CODEX_BEGIN {
            inside = true;
            continue;
        }
        if inside {
            if line.trim() == CODEX_END {
                inside = false;
            }
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    if !remove {
        let (command, args) = launch();
        kept.push_str(CODEX_BEGIN);
        kept.push_str("\n[mcp_servers.rra]\ncommand = ");
        kept.push_str(&serde_json::to_string(&command)?);
        kept.push_str("\nargs = ");
        kept.push_str(&serde_json::to_string(&args)?);
        kept.push('\n');
        kept.push_str(CODEX_END);
        kept.push('\n');
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, kept)?;
    Ok(format!(
        "{} {}",
        if remove { "removed from" } else { "added to" },
        path.display()
    ))
}

/// Run setup for one agent.
pub fn run(agent: &str, remove: bool) -> Result<String> {
    match agent {
        "claude-code" => {
            let args: Vec<String> = if remove {
                vec!["mcp".into(), "remove".into(), "rra".into()]
            } else {
                let (command, rest) = launch();
                let mut v: Vec<String> = vec!["mcp".into(), "add".into(), "rra".into(), "--".into(), command];
                v.extend(rest);
                v
            };
            match Command::new("claude").args(&args).status() {
                Ok(s) if s.success() => Ok(format!("ran: claude {}", args.join(" "))),
                _ => Ok(format!(
                    "`claude` CLI not found or failed; run it yourself:\n  claude {}",
                    args.join(" ")
                )),
            }
        }
        "cursor" => json_config(&home()?.join(".cursor/mcp.json"), remove),
        "gemini" => json_config(&home()?.join(".gemini/settings.json"), remove),
        "codex" => codex_config(&home()?.join(".codex/config.toml"), remove),
        "print" => {
            let (command, args) = launch();
            Ok(format!(
                "Any MCP client: command `{command}` with args {} (stdio).\nClaude Code: claude mcp add rra -- {command} {}",
                serde_json::to_string(&args)?,
                args.join(" ")
            ))
        }
        other => bail!("unknown agent `{other}` (claude-code, codex, cursor, gemini, print)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npx_installs_register_npx_not_the_cache_path() {
        let (c, a) =
            launch_for("/home/u/.npm/_npx/1a2b/node_modules/rust-rewrite-anything-linux-x64/bin/rra");
        assert_eq!(
            (c.as_str(), a),
            (
                "npx",
                vec!["-y".to_string(), "rust-rewrite-anything".into(), "mcp".into()]
            )
        );
        let (c, a) = launch_for("C:\\Users\\u\\AppData\\Local\\npm-cache\\_npx\\9f\\rra.exe");
        assert_eq!(c, "npx");
        assert_eq!(a.last().map(String::as_str), Some("mcp"));
        let (c, a) = launch_for("/usr/local/bin/rra");
        assert_eq!((c.as_str(), a), ("/usr/local/bin/rra", vec!["mcp".to_string()]));
    }

    #[test]
    fn json_and_codex_configs_roundtrip_without_losing_other_settings() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let j = dir.path().join("mcp.json");
        std::fs::write(&j, r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#)?;
        json_config(&j, false)?;
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&j)?)?;
        assert_eq!(v["theme"], "dark");
        assert!(v["mcpServers"]["other"].is_object() && v["mcpServers"]["rra"].is_object());
        json_config(&j, true)?;
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&j)?)?;
        assert!(v["mcpServers"]["rra"].is_null() && v["mcpServers"]["other"].is_object());

        let t = dir.path().join("config.toml");
        std::fs::write(&t, "model = \"x\"\n")?;
        codex_config(&t, false)?;
        codex_config(&t, false)?; // idempotent
        let text = std::fs::read_to_string(&t)?;
        assert_eq!(text.matches("[mcp_servers.rra]").count(), 1);
        assert!(text.starts_with("model = \"x\""));
        codex_config(&t, true)?;
        assert_eq!(std::fs::read_to_string(&t)?, "model = \"x\"\n");
        Ok(())
    }
}
