# 🪟 WinSet - Windows Configuration Toolkit

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Windows](https://img.shields.io/badge/platform-Windows-0078D4.svg)](https://www.microsoft.com/windows)

**Never manually reconfigure Windows again!** WinSet exports, imports, and applies Windows settings with one-click presets — now as a single native Rust executable.

## ✨ Features

### 📦 **Export & Import**
- Full system configuration backup with SHA-256 checksum verification
- Selective import — choose exactly which settings to apply
- Compatible with profiles exported by earlier WinSet versions

### 📦 **Winget Apps Backup & Restore** (Apps tab)
- Export every app installed through Winget/Microsoft Store to `winget_export.json`, plus a human-readable `installed_apps_with_ids.txt`
- Restore by importing that JSON, or a TXT list — **check/uncheck individual apps** to add
- Latest available versions installed by default, so backups restore cleanly on newer Windows versions

### ⚡ **One-Click Presets**
| Preset | Description |
|--------|-------------|
| 🎮 **Gaming Mode** | Maximize FPS, disable visual effects, GPU priority |
| 💻 **Developer Mode** | Show hidden files, enable PowerShell, dev settings |
| 🔒 **Privacy Max** | Block telemetry, disable camera/mic, stop tracking |
| ⚡ **Performance** | Disables visual effects for a snappier experience |
| 🔋 **Battery Saver** | Preserves battery life |

### 🎛️ **Manual Configuration**
Fine-tune 241 settings across 10 categories — appearance, File Explorer, taskbar, power, privacy, and more — with a searchable panel. Every change is logged in History and can be reverted.

### 🌗 **Light & Dark Mode**
Follows your Windows app theme on first run; toggle anytime from the header — your choice is remembered.

### 🔒 **Always Administrator**
WinSet needs admin rights for system changes, so it relaunches itself elevated automatically on start (just approve the Windows UAC prompt).

## 🚀 Quick Start

### Option 1: Download EXE (Recommended)
1. Go to the **[Releases](https://github.com/enricjake/WinSet/releases)** page.
2. Download `WinSet.exe` from the latest release.
3. Double-click it — approve the Windows UAC prompt so it can run elevated.
4. Start configuring your Windows experience!

### Option 2: Run from Source
```bash
git clone https://github.com/enricjake/WinSet.git
cd WinSet
cargo run --release -p winset-app
```
(Windows + Rust toolchain required.)

## 📜 License

MIT — see [LICENSE](LICENSE).
