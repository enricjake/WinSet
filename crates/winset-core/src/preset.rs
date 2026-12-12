//! Preset parsing/hydration, ported from `preset_manager.py` and the
//! simplified-entry handling in `storage/importer.py`.
//!
//! Two shapes exist in the wild and both parse here:
//! - **Rich** (profile-style): settings values are full
//!   `ProfileSetting` objects with `"type": "registry"`.
//! - **Simplified**: settings values are `{"value": ..., "description": ...}`
//!   keyed by a short id (e.g. `"game_mode"` in `gaming.preset.json`),
//!   hydrated against master settings by id/name at apply time.

use crate::profile::{verify_checksum, ProfileSetting};
use crate::settings::{RegistryValue, Setting};
use crate::CoreResult;
use serde::Deserialize;
use serde_json::Value as JsonValue;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum PresetSetting {
    Rich(ProfileSetting),
    Simple {
        value: JsonValue,
        description: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    pub description: String,
    pub version: String,
    pub settings: BTreeMap<String, PresetSetting>,
    /// Present on profile-style presets; verified when `from_json_str`
    /// is given `verify_checksum = true` via `from_value`.
    pub checksum: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PresetHeader {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    version: Option<String>,
}

impl Preset {
    pub fn from_value(data: &JsonValue) -> CoreResult<Self> {
        let header: PresetHeader = serde_json::from_value(data.clone())?;
        let mut settings = BTreeMap::new();
        if let Some(obj) = data.get("settings").and_then(|v| v.as_object()) {
            for (key, entry) in obj {
                let parsed = if entry.get("type").and_then(|v| v.as_str()) == Some("registry") {
                    match serde_json::from_value::<ProfileSetting>(entry.clone()) {
                        Ok(rich) => PresetSetting::Rich(rich),
                        Err(_) => continue, // Python importer skips malformed entries
                    }
                } else if let Some(map) = entry.as_object() {
                    PresetSetting::Simple {
                        value: map.get("value").cloned().unwrap_or(JsonValue::Null),
                        description: map
                            .get("description")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                    }
                } else {
                    PresetSetting::Simple {
                        value: entry.clone(),
                        description: None,
                    }
                };
                settings.insert(key.clone(), parsed);
            }
        }
        Ok(Self {
            name: header.name.unwrap_or_default(),
            description: header.description.unwrap_or_default(),
            version: header.version.unwrap_or_else(|| "1.0".to_string()),
            settings,
            checksum: data
                .get("checksum")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        })
    }

    pub fn from_json_str(text: &str) -> CoreResult<Self> {
        let value: JsonValue = serde_json::from_str(text)?;
        Self::from_value(&value)
    }

    /// Checksum verification for profile-style presets that carry one.
    /// Presets without a checksum verify as `Ok` (as in Python's
    /// preset manager, which does not demand one for builtins) —
    /// use `profile::verify_checksum` directly for strict profile files.
    pub fn verify_checksum(&self, data: &JsonValue) -> bool {
        if self.checksum.is_none() {
            return true;
        }
        verify_checksum(data)
    }
}

/// A simplified preset entry resolved against a master setting.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSetting {
    pub setting: Setting,
    pub value: JsonValue,
}

impl ResolvedSetting {
    pub fn decoded_value(&self) -> CoreResult<Option<RegistryValue>> {
        Ok(Some(RegistryValue::from_json(
            self.setting.value_type,
            &self.value,
        )?))
    }
}

/// Hydrate simplified entries against master settings — the Python
/// importer's lookup: by lowercase id, then by lowercase name, then
/// by id with `_` replaced by spaces. Unknown keys are skipped.
pub fn hydrate_simple(
    entries: &BTreeMap<String, PresetSetting>,
    masters: &[Setting],
) -> Vec<ResolvedSetting> {
    let mut resolved = Vec::new();
    for (key, entry) in entries {
        let PresetSetting::Simple { value, .. } = entry else {
            continue;
        };
        let lookup = key.to_lowercase();
        let by_spaces = lookup.replace('_', " ");
        let Some(master) = masters.iter().find(|m| {
            m.id.to_lowercase() == lookup
                || m.name.to_lowercase() == lookup
                || m.name.to_lowercase() == by_spaces
        }) else {
            continue;
        };
        resolved.push(ResolvedSetting {
            setting: master.clone(),
            value: value.clone(),
        });
    }
    resolved
}
