//! Light/dark palettes and preference persistence.
//! Ported from `src/gui/theme.py`; values must stay in sync until the
//! Python GUI is deleted at cutover.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_THEME: &str = "dark";

pub fn themes() -> BTreeMap<&'static str, BTreeMap<&'static str, &'static str>> {
    let mut dark = BTreeMap::new();
    for (k, v) in [
        ("bg", "#0f1117"),
        ("fg", "#e8eaf0"),
        ("accent", "#4fc3f7"),
        ("accent_fg", "#0f1117"),
        ("accent_active", "#0056b3"),
        ("accent_pressed", "#004085"),
        ("border", "#1e2130"),
        ("tab_bg", "#1a1d2e"),
        ("tab_selected", "#0f1117"),
        ("tab_active", "#1e2130"),
        ("surface", "#181b2a"),
        ("surface_alt", "#1e2130"),
        ("field_bg", "#1a1d2e"),
        ("muted", "#a0a4b8"),
        ("button_bg", "#1a1d2e"),
        ("button_active", "#252840"),
        ("pressed_fg", "#0f1117"),
        ("scrollbar_bg", "#2a2d3e"),
        ("scrollbar_trough", "#0f1117"),
        ("scrollbar_border", "#1e2130"),
        ("scrollbar_arrow", "#4fc3f7"),
        ("scrollbar_active", "#b8bec7"),
        ("scrollbar_pressed", "#9aa3af"),
        ("scrollbar_arrow_active", "#374151"),
        ("scrollbar_arrow_pressed", "#1f2937"),
        ("guide", "#3a3f54"),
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

#[derive(Debug, Deserialize)]
struct ThemePreference {
    theme: Option<String>,
}

pub fn load_theme_preference(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let parsed: ThemePreference = serde_json::from_str(&text).ok()?;
    parsed.theme.filter(|t| is_valid_theme(t))
}

pub fn save_theme_preference(path: &Path, theme: &str) -> bool {
    if !is_valid_theme(theme) {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let body = serde_json::json!({ "theme": theme }).to_string();
    std::fs::write(path, body).is_ok()
}
