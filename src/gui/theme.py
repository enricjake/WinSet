"""
Light/dark theme palettes and preference helpers for WinSet.

Palettes are modelled on Windows 11 Fluent Settings: a neutral
canvas colour with layered surface cards on top, a single accent
colour, and muted secondary text. Tk/ttk cannot do rounded corners
or acrylic, so the modern look comes from the layered surfaces,
spacing and the app header bar rather than effects.

This module is deliberately free of tkinter/Windows imports so the
palette and preference logic can be unit-tested anywhere. The caller
(MainWindow) supplies the Windows "apps use light theme" registry
value when resolving the initial theme.
"""

import json
from pathlib import Path

THEMES = {
    "dark": {
        "bg": "#0f1117",
        "fg": "#e8eaf0",
        "accent": "#4fc3f7",
        "accent_fg": "#0f1117",
        "accent_active": "#0056b3",
        "accent_pressed": "#004085",
        "border": "#1e2130",
        "tab_bg": "#1a1d2e",
        "tab_selected": "#0f1117",
        "tab_active": "#1e2130",
        "surface": "#181b2a",
        "surface_alt": "#1e2130",
        "field_bg": "#1a1d2e",
        "muted": "#a0a4b8",
        "button_bg": "#1a1d2e",
        "button_active": "#252840",
        "pressed_fg": "#0f1117",
        "scrollbar_bg": "#2a2d3e",
        "scrollbar_trough": "#0f1117",
        "scrollbar_border": "#1e2130",
        "scrollbar_arrow": "#4fc3f7",
        "scrollbar_active": "#b8bec7",
        "scrollbar_pressed": "#9aa3af",
        "scrollbar_arrow_active": "#374151",
        "scrollbar_arrow_pressed": "#1f2937",
        "guide": "#3a3f54",
    },
    "light": {
        "bg": "#f3f3f3",
        "fg": "#1b1b1f",
        "accent": "#0067c0",
        "accent_fg": "#ffffff",
        "accent_active": "#005da6",
        "accent_pressed": "#004e8c",
        "border": "#dcdcdc",
        "tab_bg": "#e9e9e9",
        "tab_selected": "#ffffff",
        "tab_active": "#f5f5f5",
        "surface": "#ffffff",
        "surface_alt": "#f0f0f0",
        "field_bg": "#ffffff",
        "muted": "#61616b",
        "button_bg": "#ffffff",
        "button_active": "#e8e8e8",
        "pressed_fg": "#ffffff",
        "scrollbar_bg": "#c9c9c9",
        "scrollbar_trough": "#f3f3f3",
        "scrollbar_border": "#dcdcdc",
        "scrollbar_arrow": "#0067c0",
        "scrollbar_active": "#a8a8a8",
        "scrollbar_pressed": "#8a8a8a",
        "scrollbar_arrow_active": "#1b1b1f",
        "scrollbar_arrow_pressed": "#1b1b1f",
        "guide": "#d0d0d0",
    },
}

DEFAULT_THEME = "dark"


def resolve_theme(saved=None, system_light=None):
    """Pick the initial theme name.

    A valid saved preference wins. Otherwise ``system_light`` (the
    Windows AppsUseLightTheme value: 1 = light, 0 = dark) decides.
    Falls back to dark when neither is available.
    """
    if saved in THEMES:
        return saved
    if system_light == 1:
        return "light"
    return DEFAULT_THEME


def load_theme_preference(path):
    """Return the saved theme name from a JSON prefs file, or None."""
    try:
        data = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    theme = data.get("theme") if isinstance(data, dict) else None
    return theme if theme in THEMES else None


def save_theme_preference(path, theme):
    """Persist the theme choice to a JSON prefs file. Returns success."""
    if theme not in THEMES:
        return False
    try:
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps({"theme": theme}), encoding="utf-8")
        return True
    except OSError:
        return False
