//! Settings (`commands.md` section 4.11, `schema.md` `settings`).
//!
//! One row per `Settings` field, keyed by its camelCase name, holding the field as JSON.
//! A missing row means the default of `commands.md` section 3.

use serde_json::{Map, Value};
use switchyard_model::{CoreError, Settings, SettingsPatch};
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::{Result, StoreError};

fn settings_to_map(settings: &Settings) -> Result<Map<String, Value>> {
    match serde_json::to_value(settings)? {
        Value::Object(map) => Ok(map),
        _ => Err(StoreError::Corrupt(
            "settings do not serialise to an object".into(),
        )),
    }
}

impl Store {
    /// The stored settings, defaults for every missing row. A stored value that no longer
    /// parses is [`StoreError::Corrupt`]; a row with an unknown key is ignored (a newer
    /// minor version may have written it).
    pub fn settings_get(&self) -> Result<Settings> {
        let mut map = settings_to_map(&Settings::default())?;
        let mut stmt = self.conn.prepare("SELECT key, value_json FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (key, value_json) = row?;
            if map.contains_key(&key) {
                map.insert(key, serde_json::from_str(&value_json)?);
            }
        }
        Ok(serde_json::from_value(Value::Object(map))?)
    }

    /// Applies `patch` (ranges validated by the model) and writes the fields that changed, in
    /// one transaction. Returns the new settings. On a validation failure nothing is written.
    pub fn settings_update(
        &mut self,
        patch: &SettingsPatch,
        now: EpochMs,
    ) -> std::result::Result<Settings, SettingsError> {
        let current = self.settings_get()?;
        let next = current.with_patch(patch).map_err(SettingsError::Invalid)?;
        let before = settings_to_map(&current)?;
        let after = settings_to_map(&next)?;
        let tx = self.conn.transaction().map_err(StoreError::from)?;
        for (key, value) in &after {
            if before.get(key) != Some(value) {
                tx.execute(
                    "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3) \
                     ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, \
                     updated_at = excluded.updated_at",
                    rusqlite::params![
                        key,
                        serde_json::to_string(value).map_err(StoreError::from)?,
                        now
                    ],
                )
                .map_err(StoreError::from)?;
            }
        }
        tx.commit().map_err(StoreError::from)?;
        Ok(next)
    }
}

/// Why [`Store::settings_update`] failed.
#[derive(Debug)]
pub enum SettingsError {
    /// A range or cross-field rule (`invalidArgument`, with `details.kind = 'validation'`).
    Invalid(CoreError),
    Store(StoreError),
}

impl From<StoreError> for SettingsError {
    fn from(e: StoreError) -> Self {
        SettingsError::Store(e)
    }
}

impl From<SettingsError> for CoreError {
    fn from(e: SettingsError) -> CoreError {
        match e {
            SettingsError::Invalid(core) => core,
            SettingsError::Store(store) => store.into(),
        }
    }
}
