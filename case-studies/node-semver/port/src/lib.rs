//! Rust port of npm's [node-semver](https://github.com/npm/node-semver) (ISC, © npm, Inc. and
//! contributors), ported by an AI agent driving `rra` and verified against node-semver's
//! recorded behavior. Scope: everything except `subset` and `simplifyRange`.

pub mod functions;
pub mod js;
pub mod range;
pub mod re;
pub mod semver;

pub use functions::call;
pub use semver::{JsError, Options, SemVer};
