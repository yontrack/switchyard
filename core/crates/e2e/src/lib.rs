//! `switchyard-e2e`: end-to-end harness and tests against `AppCore` with the fake CLI, no webview.
//!
//! Contract: `docs/contracts/fake-cli.md` section 7. Owner: test-engineer.
//!
//! The tests under `tests/` are the contract-fixture round trip and the fixture replay. The
//! `AppCore` scenario harness is the next step and will grow here; the `AppCore` dependency
//! (with its `test-clock` feature, README section 10 item 5) is already declared for it.

use switchyard_app as _;
