# 🪟 WinSet - Windows Configuration Toolkit

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Python 3.9+](https://img.shields.io/badge/python-3.9+-blue.svg)](https://www.python.org/downloads/)
[![Windows](https://img.shields.io/badge/platform-Windows-0078D4.svg)](https://www.microsoft.com/windows)
[![Downloads](https://img.shields.io/github/downloads/enricjake/WinSet/total)](https://github.com/enricjake/WinSet/releases)

**Never manually reconfigure Windows again!** WinSet is your all-in-one toolkit to export, import, and apply Windows settings with one-click presets.

## ✨ Features

### 📦 **Export & Import**
- Full system configuration backup
- Selective category export
- One-click restore on new systems
- Profile management for different scenarios
- Checksum verification for file integrity

### 📦 **Winget Apps Backup & Restore** (Apps tab)
- Export every app installed through Winget/Microsoft Store to a `winget_export.json`, plus a human-readable `installed_apps_with_ids.txt` beside it. Versions are not pinned by default (pinning is opt-in) so the backup stays restorable on newer Windows versions
- Restore on a fresh Windows install by importing that JSON natively (`winget import`), or by feeding WinSet an `installed_apps_with_ids.txt` list — packages are then installed one-by-one and failures are logged to `winget_reinstall_log.txt`
- On import you can **check/uncheck individual apps** to add, grouped by source; the latest available version of each selected app is installed by default (pinned versions are opt-in)
- A system restore point is created before restoring

### ⚡ **One-Click Presets**
| Preset | Description |
|--------|-------------|
| 🎮 **Gaming Mode** | Maximize FPS, disable visual effects, GPU priority |
| 💻 **Developer Mode** | Show hidden files, enable PowerShell, dev settings |
| 🔒 **Privacy Max** | Block telemetry, disable camera/mic, stop tracking |
| ⚡ **Performance** | Disable animations, high performance power plan |
| 🔋 **Battery Saver** | Extend laptop battery life automatically |
| 📺 **Media Center** | Keep system awake, optimize for media playback |

### 🌗 **Light & Dark Mode**
- Fluent-inspired layered palette (neutral canvas, surface cards, single accent) with a modern header bar
- Follows your Windows app theme on first run; toggle anytime from the header bar — your choice is remembered

### 🎛️ **Manual Configuration**
Fine-tune every aspect of Windows with a user-friendly interface:
- 🎨 **System Appearance** - Themes, colors, wallpaper, icons
- 📁 **File Explorer** - Hidden files, extensions, folder options
- 🖱️ **Taskbar & Start** - Alignment, icons, search, widgets
- ⚡ **Power Settings** - Plans, timeouts, lid actions
- 🔒 **Privacy Options** - Permissions, telemetry, tracking

## 🚀 Quick Start

### Option 1: Download EXE (Recommended)
1. Navigate to the **[Releases](https://github.com/enricjake/WinSet/releases)** page on GitHub.
2. Under the **Assets** section of the latest release (e.g., v0.1.0), download `WinSet.exe`.
3. Locate `WinSet.exe` in your Downloads folder.
4. Double-click `WinSet.exe` — WinSet always runs elevated, so it relaunches itself as administrator automatically (just approve the Windows UAC prompt).
5. Start configuring your Windows experience!

### Option 2: Run from Source
```bash
git clone https://github.com/enricjake/WinSet.git
cd WinSet
pip install -r requirements.txt
python winset.py
```

## 🔨 Building WinSet.exe

PyInstaller **cannot cross-compile** — it only builds for the host OS, so
`WinSet.exe` can only be produced on Windows:

- **On Windows:** `python scripts/build_exe.py` → `dist/WinSet.exe`
  (the script refuses to run on Linux/macOS rather than silently
  producing a useless host binary named `WinSet`)
- **Via GitHub Actions:** push to `main`, or manually run the
  "CI & Release" workflow — it builds on `windows-latest` and attaches
  `dist/WinSet.exe` to a draft release

Release tags **auto-increment by +0.0.1 patch** on each CI release
(derived from the latest release tag; `src/version.py` in the repo is
only changed when you bump it yourself with
`python scripts/build_exe.py --bump-only patch`).
