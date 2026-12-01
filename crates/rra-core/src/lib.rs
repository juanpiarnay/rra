//! Core building blocks shared by every `rra` crate.
//!
//! - [`language`]: source-language identification.
//! - [`workspace`]: the `.rra/` directory layout inside a target repo.
//! - [`ledger`]: the append-only, hash-chained evidence ledger.
//!
//! Rule of thumb: if two crates need the same type, it lives here.
//! Changing a public type in this crate requires an ADR (see `docs/adr/`).

pub mod error;
pub mod language;
pub mod ledger;
pub mod workspace;

pub use error::{Error, Result};
pub use language::Language;
pub use ledger::{Ledger, LedgerEntry, Step};
pub use workspace::RraDir;
