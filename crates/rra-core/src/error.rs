//! Error type for `rra-core`.

use std::path::PathBuf;

/// Errors produced by `rra-core`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Filesystem error, with the path that caused it.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path involved in the failing operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },

    /// A ledger or artifact could not be (de)serialized.
    #[error("invalid JSON in {path} (line {line}): {source}")]
    Json {
        /// File being read or written.
        path: PathBuf,
        /// 1-based line number (0 when not applicable).
        line: usize,
        /// Underlying error.
        #[source]
        source: serde_json::Error,
    },

    /// The ledger hash chain is broken: an entry was edited, removed or reordered.
    #[error("ledger integrity check failed at entry #{seq}: {reason}")]
    LedgerTampered {
        /// Sequence number of the first bad entry.
        seq: u64,
        /// Human-readable reason.
        reason: String,
    },

    /// `.rra/` was expected but not found.
    #[error("no .rra/ directory found in {0} (run `rra init` first)")]
    NotInitialized(PathBuf),
}

/// Convenience alias.
pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
