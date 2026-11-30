//! Serde helpers for the two optional-field conventions of `commands.md` section 1.

/// Tri-state fields (`?: T | null`): absent = unchanged, `null` = clear, value = set.
/// Rust: `Option<Option<T>>` with
/// `#[serde(default, skip_serializing_if = "Option::is_none", with = "crate::serde_helpers::double_option")]`.
/// An equivalent of `serde_with::rust::double_option`, without the dependency.
pub mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<Option<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            // Skipped by `skip_serializing_if` in practice; `null` is the faithful fallback.
            None | Some(None) => serializer.serialize_none(),
            Some(Some(inner)) => inner.serialize(serializer),
        }
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        // Reached only when the key is present: `null` gives `Some(None)`.
        Option::<T>::deserialize(deserializer).map(Some)
    }
}

/// Required nullable fields (`field: T | null` in a request): the key must be present, and
/// `null` is a meaningful value. Plain `Option<T>` would accept a missing key as `None`.
/// Rust: `#[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]`.
pub mod required_option {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<T>, D::Error> {
        // With `deserialize_with`, serde reports a missing key as an error.
        Option::<T>::deserialize(deserializer)
    }
}

/// Optional, non-nullable fields in a patch (`?: T`, never `null`): absent is `None`, `null`
/// is an error. Rust: `#[serde(default, deserialize_with = "crate::serde_helpers::not_null::deserialize")]`.
pub mod not_null {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<T>, D::Error> {
        // Reached only when the key is present.
        T::deserialize(deserializer).map(Some)
    }
}
