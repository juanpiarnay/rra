//! `rra shim js|python`: write a shim into a project. The shims ship inside the binary, so an
//! agent (or a person) who installed `rra` alone, from npm or crates.io, has them too.

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

const JS: &str = include_str!("../shims/js/rra.js");
const PYTHON: &str = include_str!("../shims/python/rra_shim.py");

/// The file name and contents of the shim for `lang`.
fn shim(lang: &str) -> Result<(&'static str, &'static str)> {
    Ok(match lang {
        "js" | "javascript" | "node" | "ts" | "typescript" => ("rra.js", JS),
        "python" | "py" => ("rra_shim.py", PYTHON),
        other => bail!(
            "no shim for `{other}`: use js or python (other languages: write a driver, see docs/PROTOCOL.md)"
        ),
    })
}

/// Write the shim for `lang` into `out`. Refuses to overwrite a different file unless `force`.
pub fn write(lang: &str, out: &Path, force: bool) -> Result<PathBuf> {
    let (name, text) = shim(lang)?;
    std::fs::create_dir_all(out)?;
    let path = out.join(name);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        if existing != text && !force {
            bail!(
                "{} exists and differs from this rra's shim; pass --force to replace it",
                path.display()
            );
        }
    }
    std::fs::write(&path, text)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_each_shim_and_protects_local_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let js = write("js", dir.path(), false)?;
        assert!(std::fs::read_to_string(&js)?.contains("record"));
        let py = write("python", dir.path(), false)?;
        assert!(py.ends_with("rra_shim.py"));
        write("js", dir.path(), false)?; // same content: fine
        std::fs::write(&js, "// edited")?;
        assert!(write("js", dir.path(), false).is_err());
        write("js", dir.path(), true)?;
        assert!(write("go", dir.path(), false).is_err());
        Ok(())
    }
}
