//! `switchyard-e2e`: end-to-end harness and tests against `AppCore` with the fake CLI, no webview.
//!
//! Contract: `docs/contracts/fake-cli.md` section 7. Owner: test-engineer.
//!
//! The library is the harness: [`rig`] builds one isolated environment (temp data directory,
//! temp home, a PATH with no `claude`, the fake CLI as the only permitted agent, a test clock),
//! [`scenario`] reads the scenario files and the run plan, and [`run`] walks a scenario's
//! `expect` list against a real `AppCore`. The tests under `tests/` are the scenario suite, the
//! cross-cutting tests, the contract-fixture round trip and the fixture replay.
//!
//! The suite needs the built `switchyard-fake-cli` and `switchyard-relay`; see
//! [`rig::NOT_BUILT`].

pub mod events;
pub mod rig;
pub mod run;
pub mod scenario;
