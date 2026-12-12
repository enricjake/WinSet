# WinSet — Complete History & Handover Log

For the next AI agent (or human) picking this project up. Read this
first, then `docs/RUST_REWRITE_PLAN.md` for the rewrite architecture.

**Current state (2026-12-12):** WinSet is a **Rust** app on `main`
(HEAD `e5cff74` cutover). The only release/tag in existence is
**`v0.0.1-alpha`** (published, exe attached). The Python app was
deleted from HEAD at cutover but remains fully recoverable from git
history (tree at `b135c49` and earlier).

**Known unfinished business (reported by the owner, not yet fixed):**

1. **Presets tab does not render properly** — major UI bug.
2. **Overall UI design is primitive** — egui defaults show through;
   theming only overrides a few visual properties.
3. **Usability has never been checked by a human** — the rewrite was
   done from a headless Linux box; GUI was compile/test/CI verified
   only. Desktop visual QA is the next task (see §7).

---

## 1. Timeline — Era 1: the Python app (2026-03 → 2026-12)

Tkinter/ttk Windows tweaking tool, PyInstaller exe, `windows-latest`
CI. 81 commits total in repo history. Key milestones (from git log):

- `20184ed` "Build app" / `b6f996e` "Ready for deployment" — first
  working app: registry tweaks via `settings.json`, presets, profiles.
- `778c3d0` "UI Design revamp and fixes", `8a91c61` Manual Config tab
  with per-setting links — the 5-tab UI (Home / Presets / Manual /
  History) and 241-entry `settings.json` (10 display categories;
  loader collapses them to 7 enum categories and actually loads
  **236** settings — 4 info-only entries + 1 entry missing
  name/hive/key are skipped; verified against both implementations).
- `ac86a4f` security hardening — registry path validation + blocked
  paths, PowerShell allow-list validation, admin checks. These rules
  were ported to Rust 1:1 in `winset-core::validate`.
- `521e49f` HistoryManager missing-method fixes — SQLite history at
  `%LOCALAPPDATA%\WinSet\history.db` (schema cloned in Rust Phase 3).
- Profile format locked in: JSON export with SHA-256 checksum over
  `json.dumps(data, sort_keys=True)` (Python default separators
  `", "`/`": "`, `ensure_ascii=True`), REG_BINARY as
  `{"__encoding__": "base64", "data": ...}`.
- Settings/presets/profile data files carried into Rust unchanged
  (now under `data/`).

Python-era releases/tags (all deleted 2026-12-12, see §3):
`v.0.0.1` (note typo'd tag), `v0.0.2`, `v0.0.3`, `v0.0.4-alpha`,
`v0.0.5-alpha` (May 2026, a real published prerelease), then a burst
of same-day `-alpha` releases during the Dec 12 session (below).

## 2. Timeline — 2026-12-12 session (single day, Python → Rust)

All commits on `main` unless noted. Times UTC-ish, same day.

| Commit | What happened |
|---|---|
| `a46fd2b` | **Winget feature**: ported `/mnt/Documents/RegistryTweaks/Winget Backup Apps/` (ExportApps.ps1 + real 58-package export) into WinSet — `src/apps/winget_manager.py` + Apps tab. Import selection dialog (check/uncheck), versions **opt-in only** (export omits `--include-versions`, import defaults latest). Plus build-script platform guard (see below). |
| `a6a2f74` | Fix: `tests/fixtures/installed_apps_with_ids.txt` was silently gitignored by blanket `*.txt` rule → Windows CI FileNotFoundError. Added `!tests/fixtures/*.txt`. **Lesson: check `git check-ignore` for new fixtures.** |
| `9a57a78` | **Always-admin startup**: removed in-app elevation confirmation; auto-relaunch via `ShellExecuteW("runas")` + `--winset-elevated` loop-guard sentinel. Version manually bumped 0.0.5→0.0.6-alpha. |
| `4b045dd` | **Light/dark mode** (Fluent-inspired palettes in `src/gui/theme.py`, saved-pref > `AppsUseLightTheme` > dark, header-bar toggle) + **auto-increment release tags** in CI (latest release tag +0.0.1 patch via `scripts/build_exe.py --compute-next-version`). |
| `cb4abfc` | **Release streamline**: workflow published *drafts* (`draft: true`) so green runs released nothing → changed to `draft: false`; removed manual-version dispatch input; dev-facing CI/build block removed from README (moved to CONTRIBUTING). Published stranded `v0.0.7-alpha` draft manually via `gh`. |
| *(no commit)* | **Release wipe**: deleted ALL 10 releases/drafts and 8 tags (`gh release delete --cleanup-tag`), incl. pre-session `v0.0.1`–`v0.0.5-alpha`. Verified empty. Decision: reboot versioning, treat Rust as if it always existed. |
| `292ee93` | Rust rewrite plan v1 (`docs/RUST_REWRITE_PLAN.md`): separate repo, version reboot. |
| `85d244c` | Plan revised (same session): **same repo** instead of separate; `src/version.py` reset to `0.0.1-alpha`. Committed locally, deliberately **not pushed** (a push would make the old Python workflow publish a Python exe into the clean namespace). |
| `13875a8` | **Phase 0 spike** on new `rust-rewrite` branch: egui Manual-tab prototype + `windows`-crate platform spike + `--probe` mode + `Rust Spike` CI (windows-latest). Probe proved on real Windows: elevated=true, registry round-trip OK, 241 settings parsed. |
| `205b649` | **Phase 1** `winset-core`: settings/loader, profiles with Python-canonical checksum, presets (rich+simplified hydration), validators, themes. Golden fixture generated *by Python* verifies in Rust; Rust re-export → Python importer accepts (identical checksum `81accbe7…`). |
| `770c10a` | **Phase 2** platform: `RegistryBackend` trait + `MemoryRegistry` fake in core; typed `WindowsRegistry` (all 6 value types), `PowerShellRunner`, restore points in `winset-windows`. |
| `867a153` | **Phases 3–6**: rusqlite history (same DB), full egui app (all 5 tabs, Winget port, profile import/export, preset wizard), `xtask` (bump/next-tag/set-version), `data/` layout, icon/version embedding via winresource. |
| `b135c49` | Fix: winresource 0.1.34 `VersionInfo` API is `set_version_info(VersionInfo::FILEVERSION, packed_u64)` — caught by CI (build.rs only compiles on Windows). |
| `e5cff74` | **Cutover**: branch merged to `main`; **entire Python tree deleted from HEAD** (no legacy folder); Rust CI replaced Python workflow; spike workflow deleted; README/CONTRIBUTING rewritten for Rust. Push published **`v0.0.1-alpha`** (19,022,336-byte `WinSet.exe`). `rust-rewrite` branch deleted local+remote. |

Version-tag chaos worth knowing: that day produced
`v0.0.5-alpha` (replaced asset) → `v0.0.6-alpha` (draft, manual
version) → `v0.0.7-alpha` (first auto-increment, draft, published by
hand) → `v0.0.8-alpha` (user's manual dispatch under old workflow,
draft — used a number) → `v0.0.9-alpha` (draft:false era) →
`v0.0.10-alpha` (docs-only push). All wiped in the reboot above.

## 3. Current architecture (Rust, HEAD)

```
Cargo.toml                  workspace; [workspace.package] version = 0.0.1-alpha
crates/winset-core/         pure domain: settings, profile (checksum), preset,
                            validate (registry/PowerShell rules), theme, platform traits + MemoryRegistry
crates/winset-windows/      windows crate 0.62: registry impl, PowerShell runner,
                            restore points, elevation, OS-theme probe
crates/winset-app/          eframe 0.37 binary "WinSet": app shell, home/manual/
                            presets/apps/history views, wizard, winget, history (rusqlite)
xtask/                      bump | next-tag | set-version on Cargo.toml
data/settings.json          241 raw entries (236 loaded as settings)
data/presets/*.preset.json  6 built-in presets (embedded via include_str!)
docs/                       RUST_REWRITE_PLAN.md, this file, icon.ico, registry_keys.md, TESTING_GUIDE.md (Python-era, stale)
.github/workflows/ci.yml    test (cargo test) → xtask next-tag → cargo build --release → publish prerelease
```

Data/user paths (shared with Python era, must not change):
- History DB: `%LOCALAPPDATA%\WinSet\history.db` (same schema)
- UI prefs: `%LOCALAPPDATA%\WinSet\ui_settings.json` (`{"theme": ...}`)
- User presets: `%USERPROFILE%\Documents\WinSet\presets\*.preset.json`

Compatibility contracts (break = data loss for users):
- Profile checksum = Python canonical JSON (see
  `crates/winset-core/src/profile.rs::python_canonical_json`).
- Preset/profile/history/winget file formats as in ADR-003 of the plan.

## 4. Build / test / release commands

```bash
cargo test --workspace                                   # all Rust tests
cargo run -p winset-app                                  # GUI (Windows; auto-elevates)
cargo run -p winset-app -- --probe                       # headless smoke: elevation/theme/registry/settings
cargo build --release --workspace                        # -> target/release/WinSet.exe (Windows)
cargo check -p winset-core -p winset-windows --target x86_64-pc-windows-gnu
cargo run -q -p xtask -- bump patch                      # bump Cargo.toml version
cargo run -q -p xtask -- next-tag v0.0.1-alpha           # -> 0.0.2-alpha
```

- CI: push to `main` → `cargo test` on `windows-latest` → next-tag
  auto-increment → publish prerelease (no draft). **Docs-only commits
  also trigger it** (no path filters) — append `[skip ci]` to the
  commit subject for docs-only pushes (used for this file).
- The `windows-gnu` cross-check on Linux cannot build `winset-app`
  (rusqlite `bundled` needs a MinGW C compiler, absent here); CI on
  Windows (MSVC) is the real build proof.
- Dev environment was headless Linux: no display (GUI never run
  locally), no sudo/MinGW, rustc 1.98 available.

## 5. API/toolchain facts (hard-won; verify before re-deriving)

- **egui/eframe 0.37**: `App::ui(&mut self, ui, frame)` (not
  `update`), `eframe::Panel::top(...)` (not `TopBottomPanel`),
  `run_native(title, options, Box::new(|cc| ...))`.
- **windows crate 0.62**: registry APIs return `WIN32_ERROR`
  (not `Result`) — wrapped by `check()` in `registry.rs`/`lib.rs`;
  `RegSetValueExW` takes `Option<&[u8]>`; ShellExecuteW needs the
  `Win32_UI_WindowsAndMessaging` feature; `encode_wide` needs
  `std::os::windows::ffi::OsStrExt`.
- **winresource 0.1.34**: `set_version_info(VersionInfo::FILEVERSION, packed_u64)`.
- **rusqlite 0.32 `bundled`**: compiles SQLite C — fine on Windows CI/MSVC.

## 6. Latent Python bugs found during the rewrite (recorded, mostly fixed in Rust)

1. `PowerShellHandler.disable_service()` builds a `;`-chained
   command that its own validator rejects (`;` ∉ allow-list) —
   verified by running Python's validator. Rust issues two commands.
2. Built-in `battery.preset.json` checksum is **invalid under
   Python's own algorithm** (hand-edited after generation). Preset
   manager never enforced builtin checksums; strict verify = profiles.
3. One settings entry (Privacy) has no `name`/`hive`/`key` — Python
   loader skips it; Rust loader mirrors (236 loaded, not 241).
4. `.gitignore` blanket `*.txt` silently ate a test fixture (above).

## 7. Known issues — START HERE (desktop follow-up)

Reported by the owner after running the published exe; **usability
has never been checked end-to-end by a human**. Prioritised:

### 7.1 Presets tab renders improperly (major)
`crates/winset-app/src/presets_view.rs::preset_cards` lays cards out
as `ui.horizontal` rows of 3 `ui.group`s each with
`ui.set_min_width(220.0)` on the group's inner UI, plus unwrapped
`ui.label`s for name/description. Suspects: min-width forcing
overflow/clipping at window width, group sizing fighting the
horizontal layout, long descriptions not wrapping, heading style
inside groups. **Fix direction:** egui `Grid` with fixed column
widths or `ui.columns`, wrapped labels (`wrap()`), consistent card
padding; test at min window size 900px and default 1100px.

### 7.2 Overall UI looks primitive
`visuals()` in `crates/winset-app/src/app.rs` only overrides
panel/window fill, text colour, selection and hyperlink. Button/
widget/state colours, spacing, corner radius and typography are
egui defaults in both themes. Fix direction: drive *all* widget
visuals (inactive/hovered/active/open, menu, code, window shadow…)
from the core palettes (`winset_core::theme`), increase spacing/
padding scale, card surfaces for grouped sections (Home/Manual rows),
consistent heading hierarchy. Tk had the same ceiling — this is the
main reason egui was chosen, so spend the effort here.

### 7.3 Usability pass (never done)
Checklist to execute on desktop, light + dark, min + default size:
- [ ] Manual tab: scroll behaviour, expand/collapse, Apply per row,
      search focus, current-value readability, long names wrap
- [ ] Apply flows actually change the registry (spot-check `regedit`
      or the History tab); revert from History works
- [ ] Preset apply + custom preset wizard (both steps, save actually
      lands in Documents\WinSet\presets and re-appears)
- [ ] Profile export → import round-trip incl. selection window
- [ ] Winget export/import (progress, selection dialog, log file)
- [ ] Dialogs: sizing, position, close buttons — note several
      windows use `.open()` bools vs Cancel-only close; check the
      X button works everywhere (`profile_import_window`,
      `winget_selection_window`, wizard in `wizard.rs`)
- [ ] Startup: UAC prompt → elevated launch, no duplicate windows;
      theme follows Windows on first run, toggle persists
- [ ] Keyboard: Tab order, Esc closes dialogs, search focus

## 8. Recovery / archaeology

- Python app: `git show b135c49:src/gui/main_window.py` (any path) —
  the cutover commit `e5cff74` deleted it from HEAD only.
- Python-era releases/tags were deleted from GitHub (2026-12-12);
  exe assets are gone, code history is intact (81 commits).
- Full rewrite rationale/decisions: `docs/RUST_REWRITE_PLAN.md` (§10
  decisions, §11 parity checklist — §11 GUI/visual items are the
  unchecked ones).
- Old Python dev docs (`docs/TESTING_GUIDE.md`,
  `docs/registry_keys.md`) predate Rust; treat as reference only.

## 9. Suggested first desktop session

1. `cargo run --release -p winset-app` on Windows; screenshot every
   tab in light + dark at 1100×750 and at minimum size.
2. Fix §7.1 (Presets layout), then §7.2 (visuals from palettes).
3. Run the §7.3 checklist; log findings here as you fix them.
4. Docs-only commits: append `[skip ci]` to avoid burning a release
   number. Every other push to `main` publishes `v0.0.N-alpha`.
