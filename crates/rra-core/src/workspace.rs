//! Layout of the `.rra/` directory inside a target repository.
//!
//! ```text
//! .rra/
//! ├── map.json          # rra map
//! ├── assessment.json   # rra assess
//! ├── plan.json         # rra plan
//! ├── captures/         # rra capture
//! └── ledger.jsonl      # every step, hash-chained
//! ```

use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Name of the directory `rra` owns inside a target repo.
pub const DIR_NAME: &str = ".rra";

/// Handle to the `.rra/` directory of a target repository.
#[derive(Debug, Clone)]
pub struct RraDir {
    root: PathBuf,
}

impl RraDir {
    /// Create `.rra/` (and `captures/`) under `repo_root` if missing. Idempotent.
    pub fn init(repo_root: &Path) -> Result<Self> {
        let root = repo_root.join(DIR_NAME);
        let captures = root.join("captures");
        std::fs::create_dir_all(&captures).map_err(|e| Error::io(&captures, e))?;
        Ok(Self { root })
    }

    /// Open an existing `.rra/` under `repo_root`.
    pub fn open(repo_root: &Path) -> Result<Self> {
        let root = repo_root.join(DIR_NAME);
        if root.is_dir() {
            Ok(Self { root })
        } else {
            Err(Error::NotInitialized(repo_root.to_path_buf()))
        }
    }

    /// Path of `.rra/` itself.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `.rra/map.json`
    #[must_use]
    pub fn map_path(&self) -> PathBuf {
        self.root.join("map.json")
    }

    /// `.rra/assessment.json`
    #[must_use]
    pub fn assessment_path(&self) -> PathBuf {
        self.root.join("assessment.json")
    }

    /// `.rra/plan.json`
    #[must_use]
    pub fn plan_path(&self) -> PathBuf {
        self.root.join("plan.json")
    }

    /// `.rra/captures/`
    #[must_use]
    pub fn captures_dir(&self) -> PathBuf {
        self.root.join("captures")
    }

    /// `.rra/ledger.jsonl`
    #[must_use]
    pub fn ledger_path(&self) -> PathBuf {
        self.root.join("ledger.jsonl")
    }

    /// Write any serialisable artifact as pretty JSON.
    pub fn write_json<T: serde::Serialize>(&self, path: &Path, value: &T) -> Result<()> {
        let body = serde_json::to_vec_pretty(value).map_err(|source| Error::Json {
            path: path.to_path_buf(),
            line: 0,
            source,
        })?;
        std::fs::write(path, body).map_err(|e| Error::io(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_is_idempotent_and_open_works() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(|e| Error::io("tmp", e))?;
        assert!(RraDir::open(tmp.path()).is_err());
        RraDir::init(tmp.path())?;
        let dir = RraDir::init(tmp.path())?;
        assert!(dir.captures_dir().is_dir());
        assert!(RraDir::open(tmp.path()).is_ok());
        Ok(())
    }
}
