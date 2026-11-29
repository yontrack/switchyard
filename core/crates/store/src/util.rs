//! Conversions between Rust values and the stored wire strings.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{Result, StoreError};

/// The wire string of a plain enum (`commands.md` section 3), so the stored value and the
/// serde form can never disagree.
pub(crate) fn enum_str<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(s)) => s,
        // Only plain string enums are passed here; anything else is a programming error that
        // the CHECK constraint would reject anyway.
        _ => String::new(),
    }
}

/// Reads a stored wire string back into its enum.
pub(crate) fn enum_from<T: DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_value(serde_json::Value::String(text.to_string()))
        .map_err(|_| StoreError::Corrupt(format!("unknown enum value {text:?}")))
}

pub(crate) fn opt_enum_str<T: Serialize>(value: &Option<T>) -> Option<String> {
    value.as_ref().map(enum_str)
}

pub(crate) fn opt_enum_from<T: DeserializeOwned>(text: Option<String>) -> Result<Option<T>> {
    text.as_deref().map(enum_from).transpose()
}

/// A stored count or position as `u32`.
pub(crate) fn to_u32(value: i64) -> Result<u32> {
    u32::try_from(value).map_err(|_| StoreError::Corrupt(format!("number out of range: {value}")))
}

/// Pushes a `usize` position or count into an SQL integer.
pub(crate) fn to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn json_text<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}
