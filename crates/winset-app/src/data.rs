//! Embedded data (settings + built-in presets) and user preset
//! folder handling. Data files live in `data/` at repo root and are
//! compiled in with `include_str!`.

use std::path::PathBuf;
use winset_core::preset::Preset;

pub const SETTINGS_JSON: &str = include_str!("../../../data/settings.json");

const BUILTIN_PRESETS: &[(&str, &str)] = &[
    (
        "gaming",
        include_str!("../../../data/presets/gaming.preset.json"),
    ),
    (
        "developer",
        include_str!("../../../data/presets/developer.preset.json"),
    ),
    (
        "privacy",
        include_str!("../../../data/presets/privacy.preset.json"),
    ),
    (
        "performance",
        include_str!("../../../data/presets/performance.preset.json"),
    ),
    (
        "battery",
        include_str!("../../../data/presets/battery.preset.json"),
    ),
    (
        "media",
        include_str!("../../../data/presets/media.preset.json"),
    ),
];

pub fn builtin_presets() -> Vec<(String, Preset)> {
    BUILTIN_PRESETS
        .iter()
        .filter_map(|(id, text)| {
            Preset::from_json_str(text)
                .ok()
                .map(|p| (id.to_string(), p))
        })
        .collect()
}

/// %USERPROFILE%\Documents\WinSet\presets (same as Python).
pub fn user_presets_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
        });
    home.join("Documents").join("WinSet").join("presets")
}

pub fn load_user_presets() -> Vec<(String, Preset)> {
    let dir = user_presets_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut presets: Vec<(String, Preset)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(preset) = Preset::from_json_str(&text) {
            let id = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            presets.push((id, preset));
        }
    }
    presets.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    presets
}

pub fn ensure_user_presets_dir() -> bool {
    std::fs::create_dir_all(user_presets_dir()).is_ok()
}
