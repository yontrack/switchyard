//! `switchyard-fake-cli`: a stand-in for the `claude` binary, driven by scenario files.
//! Specification: `docs/contracts/fake-cli.md`. It never contacts a network service and
//! never reads or writes under `~/.claude`.

pub mod args;
pub mod b64;
pub mod runtime;
pub mod scenario;
