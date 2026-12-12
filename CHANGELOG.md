# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Light & Dark mode**: Fluent-inspired light/dark palettes with a modern header bar and theme toggle. First run follows the Windows app theme; the choice is remembered.
- **Auto-incrementing release versions**: `scripts/build_exe.py --bump patch|minor|major` bumps `src/version.py`; CI derives the next +0.0.1 patch tag from the latest release (`--compute-next-version`) so consecutive releases never overwrite each other.
- **Always-admin startup**: WinSet now relaunches itself elevated automatically when started without administrator privileges, with no in-app confirmation prompt (the Windows UAC consent prompt still applies). A relaunch sentinel prevents UAC prompt loops if elevation somehow fails.
- **Winget Apps Backup & Restore**: New "Apps (Winget)" tab (and Home quick actions) to export all Winget/Microsoft Store apps to `winget_export.json`, plus a human-readable `installed_apps_with_ids.txt`; restore via native `winget import` for JSON files or per-package installs (with `winget_reinstall_log.txt` failure logging) for text lists. Ported from the standalone `ExportApps.ps1` procedure. Import offers a check/uncheck app-selection dialog and installs the latest available versions by default (versions are no longer pinned, so backups restore cleanly on newer Windows versions; pinning remains opt-in on both export and import).

## [0.1.0] - 2026-03-15

### Added
- **Export & Import utility**: Create shareable configuration backups and restore them easily on other systems.
- **One-Click Presets**: Pre-configured profiles to change the behavior of Windows instantly:
  - 🎮 **Gaming Mode** - System optimizations for high frame rates and low latency.
  - 💻 **Developer Mode** - Optimizations for power-users and coders.
  - 🔒 **Privacy Max** - Aggressive telemetry and tracking prevention.
  - ⚡ **Performance** - Disables visual effects for a snappier experience.
  - 🔋 **Battery Saver** - Preserves battery life.
- **Manual Configuration Panel**: Visually configure settings like Dark Theme, Hidden Files, File Extensions, and more.
- **Backup & Restore**: Automatically create a System Restore point before applying changes.
- **Graphical User Interface (GUI)**: User-friendly Tkinter dashboard.
