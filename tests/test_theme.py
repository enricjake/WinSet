"""Tests for src/gui/theme.py light/dark palettes and preferences."""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from src.gui.theme import (  # noqa: E402
    THEMES,
    load_theme_preference,
    resolve_theme,
    save_theme_preference,
)


def test_both_palettes_exist_with_same_keys():
    assert set(THEMES) == {"light", "dark"}
    assert set(THEMES["light"]) == set(THEMES["dark"])


def test_palettes_actually_differ():
    light, dark = THEMES["light"], THEMES["dark"]
    assert light["bg"] != dark["bg"]
    assert light["fg"] != dark["fg"]
    assert light["surface"] != dark["surface"]
    # Every colour must be a #rrggbb literal MainWindow can consume.
    for palette in THEMES.values():
        for value in palette.values():
            assert value.startswith("#") and len(value) == 7


def test_resolve_theme_precedence():
    # Saved preference wins over the system setting.
    assert resolve_theme(saved="light", system_light=0) == "light"
    assert resolve_theme(saved="dark", system_light=1) == "dark"
    # Windows AppsUseLightTheme: 1 = light apps, 0 = dark apps.
    assert resolve_theme(saved=None, system_light=1) == "light"
    assert resolve_theme(saved=None, system_light=0) == "dark"
    # Unknowns fall back to dark; junk saved values are ignored.
    assert resolve_theme(saved="sepia", system_light=None) == "dark"
    assert resolve_theme() == "dark"


def test_preference_round_trip(tmp_path):
    path = tmp_path / "WinSet" / "ui_settings.json"
    assert load_theme_preference(path) is None
    assert save_theme_preference(path, "light") is True
    assert json.loads(path.read_text(encoding="utf-8")) == {"theme": "light"}
    assert load_theme_preference(path) == "light"


def test_preference_rejects_invalid_and_survives_corruption(tmp_path):
    path = tmp_path / "ui_settings.json"
    assert save_theme_preference(path, "sepia") is False
    path.write_text("{not json", encoding="utf-8")
    assert load_theme_preference(path) is None
    path.write_text(json.dumps({"theme": "sepia"}), encoding="utf-8")
    assert load_theme_preference(path) is None
    path.write_text(json.dumps(["light"]), encoding="utf-8")
    assert load_theme_preference(path) is None
