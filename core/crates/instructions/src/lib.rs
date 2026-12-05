//! `switchyard-instructions`: global and board instructions (`commands.md` section 4.15).
//!
//! - [`validate`]: URL, ref and path rules, with the contract's `field` and `reason` values.
//! - [`compose`]: the pure composition of the text a launch passes to the CLI.
//! - [`cache`]: one bare git repository per URL, fetched through the system `git`, read with
//!   `ls-tree` and `cat-file`. Kept apart from `switchyard-worktree`, which never talks to a
//!   remote.
//! - [`sanitize`]: the error text recorded for a failed fetch.
//!
//! Nothing here logs. The composed text and the source contents are never logged or stored.

pub mod cache;
pub mod compose;
pub mod sanitize;
pub mod validate;

use sha2::{Digest, Sha256};

/// Bytes above which the UI warns (`commands.md` section 4.15).
pub const WARN_BYTES: usize = 32_768;
/// Bytes above which a launch is refused.
pub const LIMIT_BYTES: usize = 262_144;

/// Lowercase hex of SHA-256 over `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The first 32 hex digits of SHA-256 over `text`: the cache directory name of a URL and the
/// ref name of a branch under `refs/switchyard/`.
pub fn hash32(text: &str) -> String {
    let mut full = sha256_hex(text.as_bytes());
    full.truncate(32);
    full
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"test"),
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );
        assert_eq!(hash32("test"), "9f86d081884c7d659a2feaa0c55ad015");
    }
}
