//! Light/dark palettes and preference persistence.
//! Ported from `src/gui/theme.py`; values must stay in sync until the
//! Python GUI is deleted at cutover.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_THEME: &str = "dark";

pub fn themes() -> BTreeMap<&'static str, BTreeMap<&'static str, &'static str>> {
    let mut dark = BTreeMap::new();
    for (k, v) in [
        ("bg", "#202020"),
        ("fg", "#ffffff"),
        ("accent", "#4cc2ff"),
        ("accent_fg", "#000000"),
        ("accent_active", "#3a96e0"),
        ("accent_pressed", "#2b7cd3"),
        ("border", "#3d3d3d"),
        ("tab_bg", "#282828"),
        ("tab_selected", "#202020"),
        ("tab_active", "#2b2b2b"),
        ("surface", "#2b2b2b"),
        ("surface_alt", "#242424"),
        ("field_bg", "#2b2b2b"),
        ("muted", "#a3a3a3"),
        ("button_bg", "#2b2b2b"),
        ("button_active", "#323232"),
        ("pressed_fg", "#ffffff"),
        ("scrollbar_bg", "#454545"),
        ("scrollbar_trough", "#202020"),
        ("scrollbar_border", "#343434"),
        ("scrollbar_arrow", "#4cc2ff"),
        ("scrollbar_active", "#9e9e9e"),
        ("scrollbar_pressed", "#7a7a7a"),
        ("scrollbar_arrow_active", "#2b2b2b"),
        ("scrollbar_arrow_pressed", "#1f1f1f"),
        ("guide", "#4a4a4a"),
    ] {
        dark.insert(k, v);
    }
    let mut light = BTreeMap::new();
    for (k, v) in [
        ("bg", "#f3f3f3"),
        ("fg", "#1b1b1f"),
        ("accent", "#0067c0"),
        ("accent_fg", "#ffffff"),
        ("accent_active", "#005da6"),
        ("accent_pressed", "#004e8c"),
        ("border", "#dcdcdc"),
        ("tab_bg", "#e9e9e9"),
        ("tab_selected", "#ffffff"),
        ("tab_active", "#f5f5f5"),
        ("surface", "#ffffff"),
        ("surface_alt", "#f0f0f0"),
        ("field_bg", "#ffffff"),
        ("muted", "#61616b"),
        ("button_bg", "#ffffff"),
        ("button_active", "#e8e8e8"),
        ("pressed_fg", "#ffffff"),
        ("scrollbar_bg", "#c9c9c9"),
        ("scrollbar_trough", "#f3f3f3"),
        ("scrollbar_border", "#dcdcdc"),
        ("scrollbar_arrow", "#0067c0"),
        ("scrollbar_active", "#a8a8a8"),
        ("scrollbar_pressed", "#8a8a8a"),
        ("scrollbar_arrow_active", "#1b1b1f"),
        ("scrollbar_arrow_pressed", "#1b1b1f"),
        ("guide", "#d0d0d0"),
    ] {
        light.insert(k, v);
    }
    let mut all = BTreeMap::new();
    all.insert("dark", dark);
    all.insert("light", light);
    all
}

pub fn is_valid_theme(name: &str) -> bool {
    matches!(name, "light" | "dark")
}

/// Saved preference wins; else the Windows `AppsUseLightTheme` value
/// (1 = light, 0 = dark); else dark. Mirrors Python `resolve_theme`.
pub fn resolve_theme(saved: Option<&str>, system_light: Option<i64>) -> &'static str {
    if let Some(saved) = saved {
        if is_valid_theme(saved) {
            // Leak-free: return the canonical static names.
            return if saved == "light" { "light" } else { "dark" };
        }
    }
    if system_light == Some(1) {
        "light"
    } else {
        DEFAULT_THEME
    }
}

fn read_settings_map(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn write_settings_map(path: &Path, map: &Map<String, Value>) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let Ok(body) = serde_json::to_string(&Value::Object(map.clone())) else {
        return false;
    };
    std::fs::write(path, body).is_ok()
}

/// Update one key in `ui_settings.json`, preserving every other key
/// (theme, other toggles, and any unknown keys written by other tools).
fn save_setting_value(path: &Path, key: &str, value: Value) -> bool {
    let mut map = read_settings_map(path);
    map.insert(key.to_string(), value);
    write_settings_map(path, &map)
}

pub fn load_theme_preference(path: &Path) -> Option<String> {
    read_settings_map(path)
        .get("theme")
        .and_then(Value::as_str)
        .filter(|t| is_valid_theme(t))
        .map(str::to_string)
}

pub fn save_theme_preference(path: &Path, theme: &str) -> bool {
    if !is_valid_theme(theme) {
        return false;
    }
    save_setting_value(path, "theme", Value::String(theme.to_string()))
}

/// Read a boolean UI preference from `ui_settings.json`. Missing or
/// non-boolean values return `None` so callers can apply their default.
pub fn load_bool_preference(path: &Path, key: &str) -> Option<bool> {
    read_settings_map(path).get(key).and_then(Value::as_bool)
}

/// Persist a boolean UI preference additively (keeps theme and unknown keys).
pub fn save_bool_preference(path: &Path, key: &str, value: bool) -> bool {
    if key.is_empty() || key == "theme" {
        return false;
    }
    save_setting_value(path, key, Value::Bool(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("winset-theme-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("ui_settings.json")
    }

    #[test]
    fn additive_preferences_preserve_unknown_keys() {
        let path = temp_path("additive");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"theme":"dark","custom_key":{"nested":1},"winget_use_pinned":true}"#,
        )
        .unwrap();

        assert!(save_theme_preference(&path, "light"));
        assert_eq!(load_theme_preference(&path).as_deref(), Some("light"));
        assert_eq!(load_bool_preference(&path, "winget_use_pinned"), Some(true));

        assert!(save_bool_preference(&path, "winget_include_versions", true));
        assert_eq!(
            load_bool_preference(&path, "winget_include_versions"),
            Some(true)
        );
        assert_eq!(load_theme_preference(&path).as_deref(), Some("light"));

        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["custom_key"]["nested"], 1);
        assert_eq!(saved["theme"], "light");
        assert_eq!(saved["winget_use_pinned"], true);
        assert_eq!(saved["winget_include_versions"], true);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_or_invalid_preferences_fall_back_to_none() {
        let path = temp_path("missing");
        assert_eq!(load_theme_preference(&path), None);
        assert_eq!(load_bool_preference(&path, "winget_use_pinned"), None);

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"theme":"bogus","winget_use_pinned":"yes"}"#).unwrap();
        assert_eq!(load_theme_preference(&path), None);
        assert_eq!(load_bool_preference(&path, "winget_use_pinned"), None);
        assert!(!save_theme_preference(&path, "bogus"));
        assert!(!save_bool_preference(&path, "theme", true));
        assert!(!save_bool_preference(&path, "", true));

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
