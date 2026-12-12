//! Settings domain model, ported from `src/models/setting.py` and
//! `src/core/setting_loader.py`: the raw `settings.json` categories
//! plus the validated, typed `Setting`s built from them.

use crate::{CoreError, CoreResult};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
    ClassesRoot,
    CurrentConfig,
    Users,
}

impl Hive {
    pub fn from_registry_name(name: &str) -> Option<Self> {
        match name {
            "HKEY_CURRENT_USER" | "HKCU" => Some(Self::CurrentUser),
            "HKEY_LOCAL_MACHINE" | "HKLM" => Some(Self::LocalMachine),
            "HKEY_CLASSES_ROOT" | "HKCR" => Some(Self::ClassesRoot),
            "HKEY_CURRENT_CONFIG" | "HKCC" => Some(Self::CurrentConfig),
            "HKEY_USERS" | "HKU" => Some(Self::Users),
            _ => None,
        }
    }

    pub fn registry_name(self) -> &'static str {
        match self {
            Self::CurrentUser => "HKEY_CURRENT_USER",
            Self::LocalMachine => "HKEY_LOCAL_MACHINE",
            Self::ClassesRoot => "HKEY_CLASSES_ROOT",
            Self::CurrentConfig => "HKEY_CURRENT_CONFIG",
            Self::Users => "HKEY_USERS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryValueType {
    Sz,
    DWord,
    Binary,
    MultiSz,
    ExpandSz,
    QWord,
}

impl RegistryValueType {
    pub fn from_registry_name(name: &str) -> Option<Self> {
        match name {
            "REG_SZ" => Some(Self::Sz),
            "REG_DWORD" => Some(Self::DWord),
            "REG_BINARY" => Some(Self::Binary),
            "REG_MULTI_SZ" => Some(Self::MultiSz),
            "REG_EXPAND_SZ" => Some(Self::ExpandSz),
            "REG_QWORD" => Some(Self::QWord),
            _ => None,
        }
    }

    pub fn registry_name(self) -> &'static str {
        match self {
            Self::Sz => "REG_SZ",
            Self::DWord => "REG_DWORD",
            Self::Binary => "REG_BINARY",
            Self::MultiSz => "REG_MULTI_SZ",
            Self::ExpandSz => "REG_EXPAND_SZ",
            Self::QWord => "REG_QWORD",
        }
    }
}

/// A typed registry value. `Binary` serialises to/from the Python
/// `{"__encoding__": "base64", "data": ...}` wrapper (see
/// `profile.rs` / old `exporter.py` semantics).
#[derive(Debug, Clone, PartialEq)]
pub enum RegistryValue {
    Sz(String),
    DWord(u32),
    Binary(Vec<u8>),
    MultiSz(Vec<String>),
    ExpandSz(String),
    QWord(u64),
}

impl RegistryValue {
    pub fn value_type(&self) -> RegistryValueType {
        match self {
            Self::Sz(_) => RegistryValueType::Sz,
            Self::DWord(_) => RegistryValueType::DWord,
            Self::Binary(_) => RegistryValueType::Binary,
            Self::MultiSz(_) => RegistryValueType::MultiSz,
            Self::ExpandSz(_) => RegistryValueType::ExpandSz,
            Self::QWord(_) => RegistryValueType::QWord,
        }
    }

    /// Decode a JSON value as produced by the Python exporter.
    pub fn from_json(ty: RegistryValueType, value: &JsonValue) -> CoreResult<Self> {
        let parsed = match ty {
            RegistryValueType::Sz => Self::Sz(value.as_str().unwrap_or_default().to_string()),
            RegistryValueType::ExpandSz => {
                Self::ExpandSz(value.as_str().unwrap_or_default().to_string())
            }
            RegistryValueType::DWord => {
                let n = value.as_i64().ok_or_else(|| {
                    CoreError::Parse(format!("REG_DWORD value not an integer: {value}"))
                })?;
                Self::DWord(n as u32)
            }
            RegistryValueType::QWord => {
                let n = value.as_i64().ok_or_else(|| {
                    CoreError::Parse(format!("REG_QWORD value not an integer: {value}"))
                })?;
                Self::QWord(n as u64)
            }
            RegistryValueType::MultiSz => {
                let items: Vec<String> = value
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                Self::MultiSz(items)
            }
            RegistryValueType::Binary => match value {
                JsonValue::Object(map)
                    if map.get("__encoding__").and_then(|v| v.as_str()) == Some("base64") =>
                {
                    let data = map.get("data").and_then(|v| v.as_str()).unwrap_or_default();
                    let bytes = STANDARD
                        .decode(data)
                        .map_err(|e| CoreError::Parse(format!("invalid base64 binary: {e}")))?;
                    Self::Binary(bytes)
                }
                // Tolerate a raw object by keeping its canonical JSON bytes.
                JsonValue::Object(_) => Self::Binary(value.to_string().into_bytes()),
                JsonValue::String(s) => Self::Binary(s.clone().into_bytes()),
                JsonValue::Null => Self::Binary(Vec::new()),
                other => Self::Binary(other.to_string().into_bytes()),
            },
        };
        Ok(parsed)
    }

    /// Encode to the JSON form the Python exporter produces.
    pub fn to_json(&self) -> JsonValue {
        match self {
            Self::Sz(s) | Self::ExpandSz(s) => JsonValue::String(s.clone()),
            Self::DWord(n) => JsonValue::from(*n),
            Self::QWord(n) => JsonValue::from(*n),
            Self::MultiSz(items) => {
                JsonValue::Array(items.iter().map(|s| JsonValue::String(s.clone())).collect())
            }
            Self::Binary(bytes) => serde_json::json!({
                "__encoding__": "base64",
                "data": STANDARD.encode(bytes),
            }),
        }
    }
}

/// Category enum mirroring Python `SettingCategory` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingCategory {
    Appearance,
    FileExplorer,
    Taskbar,
    Power,
    Privacy,
    System,
    Keyboard,
    Mouse,
    Network,
}

impl SettingCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::FileExplorer => "file_explorer",
            Self::Taskbar => "taskbar",
            Self::Power => "power",
            Self::Privacy => "privacy",
            Self::System => "system",
            Self::Keyboard => "keyboard",
            Self::Mouse => "mouse",
            Self::Network => "network",
        }
    }

    pub fn from_str_value(value: &str) -> Option<Self> {
        Some(match value {
            "appearance" => Self::Appearance,
            "file_explorer" => Self::FileExplorer,
            "taskbar" => Self::Taskbar,
            "power" => Self::Power,
            "privacy" => Self::Privacy,
            "system" => Self::System,
            "keyboard" => Self::Keyboard,
            "mouse" => Self::Mouse,
            "network" => Self::Network,
            _ => return None,
        })
    }

    /// Display-name → category mapping (Python `CATEGORY_MAP`);
    /// unmapped display names default to `System`.
    pub fn from_display_name(name: &str) -> Self {
        match name {
            "System Appearance" => Self::Appearance,
            "File Explorer Settings" => Self::FileExplorer,
            "Taskbar & Start Menu" => Self::Taskbar,
            "Power Settings" => Self::Power,
            "Privacy Options" | "Privacy Settings" => Self::Privacy,
            "Keyboard & Mouse" | "Mouse & Keyboard Settings" => Self::Keyboard,
            "Network Settings" => Self::Network,
            _ => Self::System,
        }
    }
}

/// Raw category as written in `settings.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct RawCategory {
    pub name: String,
    #[serde(default)]
    pub settings: Vec<RawSetting>,
}

/// Raw setting entry as written in `settings.json`. Four entries are
/// info-only (no hive/type) and one has no `name` — both tolerated,
/// mirroring the Python loader.
#[derive(Debug, Clone, Deserialize)]
pub struct RawSetting {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub hive: Option<String>,
    #[serde(default, rename = "key")]
    pub key_path: Option<String>,
    #[serde(default, rename = "value")]
    pub value_name: Option<String>,
    #[serde(rename = "type", default)]
    pub value_type: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub values: Option<JsonValue>,
    #[serde(default)]
    pub example: Option<String>,
    #[serde(default)]
    pub range: Option<JsonValue>,
    #[serde(default)]
    pub format: Option<JsonValue>,
    #[serde(default)]
    pub unit: Option<JsonValue>,
}

/// A validated, typed setting ready to display/apply.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: SettingCategory,
    pub category_name: String,
    pub hive: Hive,
    pub key_path: String,
    pub value_name: String,
    pub value_type: RegistryValueType,
    /// Raw `values` field (option string or object), as in the data file.
    pub values: Option<JsonValue>,
    pub range: Option<JsonValue>,
    pub example: Option<String>,
}

impl Setting {
    /// Python loader rules: an entry only becomes a `Setting` when it
    /// has a known hive, a key, a value name and a known type.
    /// (`key` was already unescaped by JSON parsing; the loader's
    /// `\\` → `\` normalisation is applied for fidelity.)
    pub fn from_raw(raw: &RawSetting, category_name: &str) -> Option<Self> {
        let hive = Hive::from_registry_name(raw.hive.as_deref()?)?;
        let value_type = RegistryValueType::from_registry_name(raw.value_type.as_deref()?)?;
        Some(Self {
            id: safe_id(&raw.name),
            name: truncate(&raw.name, 200),
            description: truncate(raw.description.as_deref().unwrap_or(""), 500),
            category: SettingCategory::from_display_name(category_name),
            category_name: category_name.to_string(),
            hive,
            key_path: truncate(&raw.key_path.clone()?.replace("\\\\", "\\"), 512),
            value_name: truncate(raw.value_name.as_deref()?, 255),
            value_type,
            values: raw.values.clone(),
            range: raw.range.clone(),
            example: raw.example.clone(),
        })
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Python loader id generation: lowercase, every char outside
/// `[a-z0-9_]` becomes `_`; a missing name becomes `"unknown"`.
pub fn safe_id(name: &str) -> String {
    let base = if name.is_empty() { "unknown" } else { name };
    base.chars()
        .map(|c| {
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() || lower == '_' {
                lower
            } else {
                '_'
            }
        })
        .collect()
}

/// Parse the raw categories from a `settings.json` document.
pub fn parse_categories(json_text: &str) -> CoreResult<Vec<RawCategory>> {
    Ok(serde_json::from_str(json_text)?)
}

/// Build validated settings (info-only entries dropped, as in Python).
pub fn build_settings(categories: &[RawCategory]) -> Vec<Setting> {
    let mut out = Vec::new();
    for category in categories {
        for raw in &category.settings {
            if let Some(setting) = Setting::from_raw(raw, &category.name) {
                out.push(setting);
            }
        }
    }
    out
}

/// Convenience: parse + build in one call.
pub fn load_settings(json_text: &str) -> CoreResult<Vec<Setting>> {
    Ok(build_settings(&parse_categories(json_text)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_id_matches_python_loader() {
        assert_eq!(safe_id("Hidden Files"), "hidden_files");
        assert_eq!(
            safe_id("Wallpaper Style (Stretch/Fill/Fit)"),
            "wallpaper_style__stretch_fill_fit_"
        );
        assert_eq!(safe_id(""), "unknown");
        assert_eq!(safe_id("Über"), "_ber");
    }

    #[test]
    fn binary_json_round_trip_matches_python_shape() {
        let value = RegistryValue::Binary(vec![1, 2, 255]);
        let json = value.to_json();
        assert_eq!(
            RegistryValue::from_json(RegistryValueType::Binary, &json).unwrap(),
            value
        );
        assert_eq!(json["__encoding__"], "base64");
    }
}
