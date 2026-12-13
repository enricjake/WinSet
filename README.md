# 🪟 WinSet — Windows Configuration Toolkit

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Windows](https://img.shields.io/badge/platform-Windows-0078D4.svg)](https://www.microsoft.com/windows)
[![CI](https://github.com/enricjake/WinSet/actions/workflows/ci.yml/badge.svg)](https://github.com/enricjake/WinSet/actions/workflows/ci.yml)

**Never manually reconfigure Windows again.** WinSet backs up, restores, and
applies Windows settings with one-click presets — now as a single native Rust
executable (`WinSet.exe`), with no separate Python installation needed.

> ⚠️ **WinSet writes to the real Windows registry, elevated.** Before a big
> change, export a profile (Home → **Export Settings**) and/or create a
> restore point (Home → **Create Restore Point**). Batch applies try to
> create a restore point first; single Manual applies do not — see
> Safety below.

WinSet is under active development and releases are published as
prereleases. The current build includes a five-tab interface: **Home,
Presets, Manual Configuration, Apps (Winget), and History**.

## ✨ Features at a glance

| Tab | Shortcut | What it does |
| --- | --- | --- |
| 🏠 Home | `Ctrl+1` | Quick actions (export/import profile, restore point, Winget backup/restore), system-tool launchers, and counts of settings / presets / recorded changes. |
| 📦 Presets | `Ctrl+2` | Six built-in one-click presets plus your own custom presets, with a two-step wizard to create them. |
| 🎛️ Manual | `Ctrl+3` | Fine-tune individual settings across 10 categories, with search and per-type editors. |
| 🧩 Apps (Winget) | `Ctrl+4` | Back up every app installed via Winget / Microsoft Store, and restore them on a fresh install. |
| ↺ History | `Ctrl+5` | A log of applied changes with one-click revert (with confirmation). |

## 🛟 Safety — restore points & revert

WinSet is deliberately conservative about undoing changes:

- **Batch applies** — presets, profile import, custom-preset wizard applies,
  and Winget app restore — **try to create a System Restore point first**
  (`WinSet Before Apply: …` / `WinSet Before Winget Import`). If restore-point
  creation fails (most commonly because System Protection is disabled, the
  app is not elevated, or Windows is throttling restore-point creation), the
  batch continues and the status bar says so. Treat that message seriously:
  for a large batch, enable System Protection or wait and re-apply.
- **Single-setting Manual applies do not create a restore point.** Before a
  manual sweep, use Home → **Create Restore Point** yourself.
- **Every Manual and batch registry change is recorded in History** and can
  be reverted (see History below).
- **Registry paths and PowerShell commands are validated before use:**
  blocked registry paths are refused, value names/paths must match a strict
  character allow-list, and PowerShell is only ever invoked through a
  validated, encoded command — never through a shell string built from
  user input.
- **Profile imports are checksum-verified** (SHA-256) before anything is
  applied; a tampered or corrupt profile is rejected.

> 💡 Recommended habit before experimenting: Home → **Export Settings**,
> then Home → **Create Restore Point**, then make your changes. Test
> destructive tweaks in a Windows Sandbox or VM first if you can.

## 🎛️ Manual Configuration

Fine-tune **236 settings** (loaded from 241 catalog entries — 5 entries are
info-only or incomplete and are skipped, in 10 categories):

| Category | Catalog entries |
| --- | --- |
| System Appearance | 23 |
| File Explorer Settings | 24 |
| Taskbar & Start Menu | 27 |
| Power Settings | 43 |
| Privacy Settings | 31 |
| Mouse & Keyboard Settings | 23 |
| Regional & Language Settings | 19 |
| Accessibility Settings | 24 |
| Gaming Settings | 11 |
| System & Performance | 16 |

- **Search** matches setting names and descriptions; typing in the sidebar
  search jumps straight to Manual results. **Refresh values** re-reads the
  current registry state and clears pending edits.
- Each row shows the setting name and its **current value in human-readable
  form** where the catalog defines labels (for example option names, power
  plan names, or "Not set" for a missing value). Display is friendly; the
  underlying value applied, logged, and exported stays the raw registry
  value.
- Editors adapt to the value type: **option buttons** for enumerated
  choices, a **slider** for ranged numeric settings, and a **text field**
  otherwise (DWORD, QWORD, REG_SZ, REG_EXPAND_SZ, REG_MULTI_SZ, and
  REG_BINARY are all supported). A value that does not exist yet is shown
  as *Not set* with an empty editor — pressing **Apply** without entering
  anything applies nothing, rather than writing a placeholder.
- Applying a row writes that one value immediately and logs it in History.
  Manual applies are instant and synchronous; batch applies run in the
  background with progress in the status bar.

## 📦 Presets

One-click configuration bundles. Applying a preset is a batch apply: a
restore point is attempted first, then each setting is written and logged,
and the status bar reports how many succeeded and how many failed — check
that count against the description.

| Preset | Description |
| --- | --- |
| 🎮 **Gaming Mode** | Optimize Windows for maximum gaming performance. |
| 💻 **Developer Mode** | Configure Windows for software development. Shows hidden files/extensions, enables developer mode, relaxes execution policies. |
| 🔒 **Privacy Max** | Maximum privacy and security. Disables telemetry, turns off advertising ID, restricts Cortana. |
| ⚡ **Performance** | Optimize for maximum speed. Disables UI transparency, window animations, and drop shadows. |
| 🔋 **Battery Saver** | Extend laptop battery life. Limits background apps and forces dark mode to save OLED power. |
| 🎬 **Media Center** | Optimize for media playback. Disables background notifications and toast popups to ensure uninterrupted viewing. |

> **Known issue:** most *Gaming Mode* entries currently do not match the
> master setting catalog, so applying it may apply fewer settings than its
> description suggests (the Game Mode entry itself resolves). The other
> five built-in presets use self-contained registry entries and are
> unaffected. Aligning the Gaming entries with the catalog is planned —
> see Known limitations below.

### Custom presets

- **Create Custom Preset** (Presets tab) opens a two-step wizard: select
  settings (with filtering), then configure their values. From step 2 you
  can **Save to File…** or **Apply Settings** immediately.
- Saved presets live in `%USERPROFILE%\Documents\WinSet\presets\` as
  `<name>.preset.json` files. **Create Presets Folder** creates that folder
  and opens it in Explorer; **Refresh** reloads custom presets after you
  drop files in manually. Any `.json` preset file in that folder is loaded.
- Custom presets appear under **Custom Presets** alongside the built-ins.

## 💾 Profiles — export & import

A profile is a portable snapshot of your current setting values, in JSON
with a SHA-256 checksum.

- **Export** (Home → **Export Settings**, or the Apps flow for Winget):
  choose a destination (default name `winset_profile.json`). The export
  contains every setting that **currently has a value set** on this machine.
- **Import** (Home → **Import Settings**): the file's checksum is verified
  first — a modified or corrupt file is rejected. You then get a selection
  window where you can **Select All / Deselect All** and check/uncheck
  individual settings before confirming. The confirmed subset is applied as
  a batch (restore point attempted first).
- **Compatibility:** checksums use the exact canonical JSON form of earlier
  WinSet (Python-era) exports, so profiles exported by earlier versions
  verify and import here, and profiles exported here verify there. Preset
  files are intentionally more lenient than profiles and their checksums
  are not enforced.

## 🧩 Apps (Winget) backup & restore

Back up your installed apps so a fresh Windows install can be rebuilt with
one import. Requires `winget` (install **App Installer** from the
Microsoft Store if the tab reports it missing).

- **Backup (Export Installed Apps…):** writes the `winget` export JSON you
  choose (default `winget_export.json`) plus a human-readable
  `installed_apps_with_ids.txt` list next to it. An optional checkbox pins
  exact installed versions (`--include-versions`); by default the latest
  available versions are restored instead, so backups restore cleanly on
  newer Windows versions.
- **Restore (Import Apps…):** accept either a `winget` export `.json` or an
  `installed_apps_with_ids.txt` list. A selection window groups packages by
  source (Microsoft Store / winget) and lets you check/uncheck individual
  apps, with Select All / Deselect All. A restore point is attempted before
  installing begins. By default the latest versions are installed; tick
  **Use pinned versions** to install the exact versions from the backup.
  Failures are written to `winget_reinstall_log.txt` beside the imported
  file.

## ↺ History & revert

- Home shows how many changes are recorded; the History tab lists the most
  recent 200 entries (timestamp, setting, old → new value), marking failed
  and already-reverted entries.
- **Revert Selected Change** asks for confirmation, then restores the
  previous value — or **deletes the value** if it did not exist before the
  change. The revert itself is logged as a new history entry and the
  original entry is marked reverted.
- Logging covers Manual-tab applies and batch applies (presets, profile
  import, wizard). The database lives at
  `%LOCALAPPDATA%\WinSet\history.db` (SQLite) and keeps the same schema as
  earlier WinSet versions, so history carries over upgrades.

## 🌗 Appearance, elevation & system tools

- **Light & dark mode:** the first run follows your Windows app theme;
  toggle anytime with the ☀/☾ button at the bottom of the sidebar. Your
  choice is remembered in `%LOCALAPPDATA%\WinSet\ui_settings.json`.
- **Always administrator:** WinSet relaunches itself elevated on start
  because system settings need admin rights — just approve the Windows UAC
  prompt. A loop guard prevents repeated prompts if elevation fails; if
  relaunch is declined the app continues unelevated and admin-only changes
  will fail.
- **Home → System Tools** launches Control Panel, Services, MSConfig, Task
  Manager, Programs & Features, and Network Settings.
  > **Known issue:** Services, Programs & Features, and Network Settings
  > may fail to open on some systems (they are spawned directly rather than
  > via `mmc`/`control.exe`), while the status bar may still claim they
  > opened. A fix is planned — see
  > Known limitations below.

## 🚀 Installation & requirements

### Option 1: Download the EXE (recommended)

1. Go to the **[Releases](https://github.com/enricjake/WinSet/releases)**
   page.
2. Download `WinSet.exe` from the latest release.
3. Double-click it and approve the Windows UAC prompt so it can run
   elevated.
4. Start configuring your Windows experience!

Requirements: a 64-bit Windows installation (Windows 10/11 targets; the
app is built and CI-tested on current Windows), administrator rights (the
app requests them itself), and — only for the Apps tab — `winget`
(**App Installer** from the Microsoft Store). The EXE is not code-signed,
so SmartScreen may warn on first launch; verify the download came from the
Releases page above.

### Option 2: Run from source

```powershell
git clone https://github.com/enricjake/WinSet.git
cd WinSet
cargo run --release -p winset-app
```

(Windows + a stable Rust toolchain with the MSVC target required; see
Building from source below.)

## 🔨 Building from source & development

Prerequisites: Windows, stable Rust (`rustup`), and MSVC build tools. The
published binary is the `winset-app` package but is named `WinSet.exe`.

```powershell
cargo run --release -p winset-app            # GUI (relaunches elevated)
cargo build --release --workspace            # -> target\release\WinSet.exe
cargo run -p winset-app -- --probe           # headless registry smoke check
cargo fmt --all -- --check                   # formatting gate
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -q -p xtask -- bump patch          # or: minor | major
cargo run -q -p xtask -- next-tag [vX.Y.Z ...]
cargo run -q -p xtask -- set-version X.Y.Z[-suffix]
```

> ⚠️ **Tests and `--probe` are not read-only on Windows:** they write and
> delete real values under `HKCU\Software\WinSet\*`. Run them in CI, a VM,
> or Windows Sandbox — not on a machine that must stay unmodified. CI runs
> formatting, clippy, tests, a release build, and the probe on every pull
> request; pushes to `main` additionally stamp the next release version
> and publish a prerelease with `WinSet.exe` attached. The in-repo version
> lives in `[workspace.package]` in the root `Cargo.toml` and is bumped
> with `xtask`, not by hand.

Settings and built-in presets under `data/` are embedded with
`include_str!` — edits there require a rebuild to take effect.

### Project layout

| Path | What it is |
| --- | --- |
| `crates/winset-core` | Pure domain logic: settings/catalog parsing, profiles & checksums, presets, theme, validators, registry value codecs. No Win32, no GUI. |
| `crates/winset-windows` | Windows platform layer: typed registry backend, allow-listed PowerShell runner, restore points, elevation, OS-theme probe. |
| `crates/winset-app` | The eframe GUI (`WinSet.exe`): Home/Presets/Manual/Apps/History views, SQLite change history, Winget backup/restore. |
| `xtask` | Release/version automation (bump, next-tag, set-version). |
| `data/` | Product data embedded in the binary: `settings.json` and the six built-in presets under `data/presets/`. |

## 🗂️ Files, folders & formats

| Path | Purpose |
| --- | --- |
| `%LOCALAPPDATA%\WinSet\history.db` | Change history (SQLite; same schema as earlier versions). |
| `%LOCALAPPDATA%\WinSet\ui_settings.json` | UI preferences (theme choice). |
| `%USERPROFILE%\Documents\WinSet\presets\*.preset.json` | Your custom presets (created by the wizard; drop files here and Refresh). |
| *chosen path* (`winset_profile.json` by default) | Exported profile (checksum-verified on import; compatible with earlier WinSet exports). |
| *beside the Winget export* | `installed_apps_with_ids.txt` list; `winget_reinstall_log.txt` for restore failures. |

On-disk formats are shared with earlier WinSet versions and treated as
stable public contracts: profile schema/checksum, preset schema, history
schema, Winget JSON/TXT, and the paths above. Changes are additive only.

## ⌨️ Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+1` … `Ctrl+5` | Switch to Home / Presets / Manual / Apps / History |

## 🗓️ Roadmap — next feature: Toolbar (scheduled for tomorrow)

> **Status: planned, not in current builds.** Tomorrow's update adds a
> classic menu **toolbar** across the top of the window — **File, Options,
> View**, plus Tools and Help — duplicating existing actions through their
> current code paths (no forked logic), with checkmarks for toggle state.
> Existing sidebar/Home buttons stay where they are.

### File

| Menu item | Existing action it triggers |
| --- | --- |
| Export Profile… (`Ctrl+E`) | Home → Export Settings; save dialog, exports settings that currently have a value. |
| Import Profile… (`Ctrl+O`) | Home → Import Settings; pick file → checksum check → selection window. |
| Export Winget Apps… | Switch to Apps tab, then its export dialog (`winget_export.json` + `.txt` list). |
| Import Winget Apps… | Switch to Apps tab, then its import dialog (`.json` / `.txt` → selection window). |
| Create Custom Preset… | Presets tab wizard (Step 1: select settings). |
| Open Presets Folder | Create `%USERPROFILE%\Documents\WinSet\presets` if needed and open it in Explorer. |
| — | Separator |
| Exit | Close the window (cancelled cleanly if a background task is running, with a status-bar note). |

### Options

| Menu item | Existing action / state |
| --- | --- |
| Dark Mode (checkmark) | Sidebar theme toggle; preference persisted to `ui_settings.json`. |
| Create Restore Point… | Home → Create Restore Point background task. |
| Refresh Current Values | Manual → Refresh values (clears pending edits). |
| Refresh Presets | Presets tab Refresh (reloads custom presets from disk). |
| Refresh History | History tab Refresh (re-reads `history.db`). |
| — | Separator |
| Pin exact versions on Winget export (checkmark) | Apps tab `--include-versions` checkbox. |
| Use pinned versions on Winget import (checkmark) | Apps tab pinned-versions checkbox (default: latest). |

### View

| Menu item | Behavior |
| --- | --- |
| Home / Presets / Manual Configuration / Apps (Winget) / History (radio checkmark, `Ctrl+1`…`Ctrl+5`) | Switch tabs, identical to sidebar selection; History also refreshes its list, as today. |
| Focus Search (`Ctrl+F`) | Focus the sidebar “Find a setting” box and jump to Manual results on typing, as today. |
| Expand All Settings (Manual) | Expand every Manual row (`Ctrl+Shift+E`); new in this update. |
| Collapse All Settings (Manual) | Collapse every Manual row (`Ctrl+Shift+C`); new in this update. |

### Tools & Help

| Menu | Items |
| --- | --- |
| Tools | Create Restore Point…; Export/Import Profile; Backup/Restore Winget Apps; the six Home → System Tools launchers (Control Panel, Services, MSConfig, Task Manager, Programs & Features, Network Settings). |
| Help | Keyboard Shortcuts (dialog listing the shortcuts above); About WinSet (version dialog). |

### Toolbar acceptance criteria

1. Menu bar renders above the sidebar/central area at the 900×600 minimum
   window size and the 1100×750 default, in both themes, with no clipped
   or overlapping controls.
2. Every menu item calls the **same** handler as the existing button it
   duplicates (profile dialogs, wizard, Winget dialogs, theme toggle,
   refreshes) — one code path per action.
3. Checkmarks/radio state always reflects live state: current tab, dark
   mode, and both Winget version checkboxes.
4. Shortcuts require the advertised modifier: tab switching must not fire
   while typing plain digits in a text field, and shortcut labels in menus
   match the handlers exactly.
5. Batch actions are disabled (greyed, with tooltip) while a background
   task is busy, instead of silently doing nothing.
6. No new on-disk formats: any persisted toggle reuses
   `ui_settings.json` additively and defaults to today's behavior when
   absent; no profile/preset/history/Winget format changes.
7. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo test --workspace`, release build, and `--probe` all green, plus a
   visual pass at 900×600 and 1100×750 in light and dark.

## ⚠️ Known limitations

- **Gaming Mode preset is partially wired** — most entries don't match the
  master catalog yet, so applying it may change fewer settings than its
  description suggests (see Presets below). The other five built-in
  presets apply their self-contained registry entries normally.
- **Some System Tools launchers may fail silently** — Services, Programs &
  Features, and Network Settings can fail to open while Home still reports
  “Opened …”. Launch those tools manually until the launcher fix lands.
- **Restore points can fail if System Protection is off** (or Windows
  throttles how often points may be created). Batch applies continue after
  a failed restore point and say so in the status bar — check it.
- **Winget features need `winget`** (App Installer). Individual packages
  may fail to restore on a different Windows version; failures are logged
  to `winget_reinstall_log.txt`.
- **Not code-signed.** Downloads may trigger a SmartScreen warning — only
  run `WinSet.exe` obtained from the Releases page.
- **Prerelease software.** Releases are published as prereleases while the
  UI is finalized; formats are stable (see
  Files, folders & formats below), but expect
  frequent updates.

## ❓ FAQ

**Does WinSet need administrator rights?**
Yes — most settings live under `HKEY_LOCAL_MACHINE` or require elevation to
write. WinSet relaunches itself elevated (approve the UAC prompt); if you
decline, it continues unelevated and admin-only writes will fail.

**Can I undo a change?**
Yes. Single-setting Manual applies create no restore point, but every
change is recorded in History and can be reverted (with confirmation) to
its previous value — or deleted if it did not exist before. Batch applies
additionally attempt a System Restore point first.

**Can I move my settings to a new PC?**
Export a profile here, import it there (checksum-verified, with a
per-setting selection step), and export/restore your Winget apps the same
way from the Apps tab.

**Is my data sent anywhere?**
No. WinSet has no telemetry, accounts, or network features of its own; it
only reads/writes local files, the registry, and runs local tools
(`winget`, PowerShell restore points, system launchers) that you trigger.

**Where do custom presets go?**
`%USERPROFILE%\Documents\WinSet\presets\` — the wizard saves there, the
Presets tab can create/open the folder, and Refresh picks up files you
drop in yourself.

## 🤝 Contributing & license

Bug reports and feature requests are welcome via GitHub Issues (include
your Windows version, steps to reproduce, and screenshots); pull requests
should target a feature branch. See [CONTRIBUTING.md](CONTRIBUTING.md) for
setup and PR steps, and [CHANGELOG.md](CHANGELOG.md) for release history.

MIT — see [LICENSE](LICENSE).
