# WinSet Rust Rewrite — Overhaul Plan

**Status:** Decisions recorded 2026-12-12 (§10) · **Date:** 2026-12-12
**Scope:** Full rewrite of WinSet (Python/Tkinter + PyInstaller) in Rust.
This document is the plan. No Rust code exists yet.
**Decisions:** egui spike first (Phase 0) · **same repo**, restructured
to a Rust-native layout (ADR-007) · **version reboot stands**: all
releases, drafts and tags were deleted 2026-12-12; versioning restarts
at `0.0.1-alpha` — treat the Rust app as what WinSet always was.

---

## 1. Executive summary

WinSet today is a single-developer Windows tweaking tool: 241 registry
settings across 10 categories, 6 presets, profile export/import with
checksums, SQLite change history, Winget app backup/restore, system
restore points, always-admin elevation, light/dark themes — shipped as
a 14 MB PyInstaller exe that embeds a frozen Python interpreter.

A Rust rewrite buys:

- **One native exe, no interpreter.** No PyInstaller freeze step, no
  Python runtime quirks, faster startup, smaller and more predictable
  artifact (`cargo build --release` on the existing `windows-latest` CI).
- **Type-safe registry engine.** The Python code hand-validates hive
  names, key paths, value types and PowerShell command strings at
  runtime. In Rust most of that becomes compile-time types
  (`RegistryValue` enum, `Hive` enum) plus a small, tested validation
  layer where strings genuinely must be checked.
- **A GUI that can actually be modernised.** Tk/ttk is at its ceiling
  (no rounded corners, manual repaint plumbing for theming). A native
  Rust GUI gets proper theming, DPI behaviour and a maintainable
  view layer.
- **One toolchain for app + release automation.** Version bumping and
  next-tag computation (today Python scripts + PowerShell in CI) become
  a small `xtask` in the same workspace.

Cost honesty: this is a **rewrite of ~7,800 lines of application code**
(3,811 of them in one GUI file) plus 91 tests and a pile of hard-won
edge-case behaviour (checksum canonicalisation, registry validation
rules, preset hydration, winget source handling). The plan below is
parity-first: reproduce behaviour, port the tests/fixtures, then polish.

## 2. Current state (inventory, 2026-12-12)

| Area | Today |
|---|---|
| App code | ~7,800 LOC Python (`src/` + `winset.py`), 11,843 incl. tests/scripts |
| GUI | Tkinter/ttk, 5 tabs, one 3,811-line `main_window.py` |
| Settings data | `src/resources/settings.json`: **241 settings / 10 categories** |
| Presets | 6 built-in `.preset.json` + user presets in `%USERPROFILE%\Documents\WinSet\presets` |
| Profiles | JSON export/import, SHA-256 checksum over canonical JSON |
| History | SQLite at `%LOCALAPPDATA%\WinSet\history.db` |
| Platform | `winreg` registry access, hardened PowerShell subprocess (absolute path, EncodedCommand, allow-list validation), System Restore via `Checkpoint-Computer` |
| Winget | Export JSON (+ derived TXT), native `winget import` or per-package install, selection dialog, reinstall log |
| Startup | Auto-elevate via `ShellExecuteW("runas")` + `--winset-elevated` loop guard |
| Themes | Light/dark palettes (`src/gui/theme.py`), saved pref > `AppsUseLightTheme` > dark |
| Tests | 91 test functions (pytest), CI on `windows-latest` |
| Release | PyInstaller onefile exe; CI auto-increments patch tag from latest release |

## 3. Goals / non-goals

**Goals**

1. Feature parity with the Python app at cutover (§11 checklist is the gate).
2. Byte-compatible data formats: existing profiles, presets, history DB,
   winget exports and user preset folders keep working in the Rust app,
   and Rust-written profiles import cleanly in the last Python release.
3. Single native `WinSet.exe` from `cargo`, built by the same
   `windows-latest` CI with auto-incremented tags.
4. Keep every safety property: restore point before applying, registry
   path validation, PowerShell allow-listing, checksum verification,
   history logging of every change.
5. Structure the GUI as small view modules over a pure core, so the
   3,811-line file never happens again.

**Non-goals (initially)**

- No Linux/macOS version. WinSet is Windows-only by definition
  (registry, Winget, restore points); Rust keeps the core portable but
  the app targets Windows only.
- No redesign-first. Parity first; visual polish after the checklist passes.
- No cloud sync, telemetry, auto-update, or plugin system.
- No dropping the Python app until the parity gate passes (§11).

## 4. Target architecture

```mermaid
graph TD
    GUI["winset-app (binary)\neframe GUI + views"] --> CORE["winset-core\nsettings, profiles, presets,\ntheme, validation"]
    GUI --> HIST["winset-history\nrusqlite"]
    GUI --> PLAT["winset-windows\nregistry, PowerShell,\nrestore points, elevation"]
    GUI --> WING["winset-winget\nparse + spawn winget"]
    CORE --> DATA["embedded data\nsettings.json, presets"]
    PLAT --> WINAPI["windows crate\nWin32 APIs"]
    GUI --> PROC["std::process\nwinget / powershell.exe"]
    CORE -.traits.-> GUI
```

Workspace (start simple — three crates, grow only if needed):

```
Cargo.toml                  # workspace; [workspace.package] version = source of truth
crates/
  winset-core/              # pure domain logic, NO windows/tk dependencies
    src/lib.rs
    settings.rs             # Setting, Category, SettingValue (from models/setting.py)
    loader.rs               # settings.json parsing (from core/setting_loader.py)
    profile.rs              # Profile + checksum (from models/profile.py, storage/*)
    preset.rs               # preset load/apply/hydrate (from presets/preset_manager.py)
    theme.rs                # palettes + preference (from gui/theme.py)
    validate.rs             # registry path + PowerShell command validation
  winset-windows/           # Windows platform impls behind core traits
    src/registry.rs         # RegistryBackend via `windows` crate
    src/powershell.rs       # allow-listed EncodedCommand runner
    src/system.rs           # restore points, power plans, services, elevation, OS theme
  winset-app/               # binary: GUI + history + winget glue
    src/main.rs             # elevation check -> relaunch -> run GUI
    src/app.rs              # top-level state, header bar, notebook-equivalent tabs
    src/views/{home,presets,manual,apps,history}.rs
    src/history.rs          # rusqlite, same schema/path as Python
    src/winget.rs           # winget export/import (from apps/winget_manager.py)
    src/dialogs.rs          # import selection, preset wizard, confirmations
xtask/                      # bump-version, next-tag, release helpers (port of scripts/build_exe.py logic)
data/                       # settings.json + built-in *.preset.json (moved, embedded via include_str!)
```

Key structural rules:

- **`winset-core` has no FFI and no GUI.** Everything testable without
  Windows lives here; trait objects (`RegistryBackend`,
  `ProcessRunner`, `SystemInfo`) let unit tests use in-memory fakes —
  the Rust analogue of today's mock-registry pytest fixtures.
- **Views are thin.** Each view renders from an `AppState` and emits
  intents; the 241-setting manual tab is a list over core types, not
  1,500 lines of widget construction.
- **Blocking work off the UI thread.** Registry batches, restore
  points and winget installs run on `std::thread`s reporting back over
  an `mpsc` channel; the GUI loop wakes on events. No tokio needed
  (see ADR-005).

## 5. GUI framework decision (ADR-001)

Verified against current docs (Context7, Dec 2026): eframe 0.37's
`App` trait now uses `ui()` (formerly `update()`), launched via
`eframe::run_native`; Slint uses declarative `.slint` components with
Rust callbacks/models.

| Criterion | **eframe/egui** | **Slint** | **Iced** | **Tauri** |
|---|---|---|---|---|
| Paradigm | Immediate mode, all-Rust | Declarative `.slint` + Rust | Elm-style, all-Rust | Web frontend + Rust backend IPC |
| Dynamic 241-row settings UI | Natural (loops in code) | Models + delegates, more boilerplate per row type | Good (state machines) | HTML/JS templating, fine |
| Fluent look | Manual styling (we already own palettes) | Design language, native-feeling controls | Custom styling work | Easiest pretty UI (CSS) |
| Runtime deps | None (native, self-contained) | None | None | WebView2 (present on Win11, not guaranteed Win10) |
| Async/command model | Threads + channels (DIY) | Callbacks/timers | Built-in async commands | JS↔Rust IPC everywhere |
| Churn risk | API moved recently (`update`→`ui`) — pin version | Stable-ish, own language to learn | Frequent breaking releases | JS toolchain + webview surface |
| Binary/ship | One exe, tiny | One exe | One exe | Exe + frontend assets |

**Decision (2026-12-12): eframe/egui, spike first.** Phase 0 (§7)
prototypes the Manual tab (the hardest dynamic screen) in egui and —
only if egui's immediate mode fights the settings list — evaluates
Slint for one week before committing. Tauri/Iced are rejected for this
app: Tauri adds a web stack + WebView2 dependency to an admin tool
that must stay a boring single exe; Iced's churn is the wrong risk for
a solo maintainer.

## 6. Key decisions (ADRs, summarized)

### ADR-002 — Windows APIs via the `windows` crate
`microsoft-windows-rs` (`windows` crate, feature-gated:
`Win32_System_Registry`, `Win32_Foundation`, `Win32_Security`, …)
instead of hand-written `winapi` FFI. All `unsafe` is confined to
`winset-windows`, each block with a SAFETY comment. Elevation
(`ShellExecuteW` runas + token-elevation check), registry CRUD,
OS theme detection (`AppsUseLightTheme`) live here. PowerShell keeps
today's hardening: absolute `powershell.exe` path, UTF-16LE
EncodedCommand, character allow-list, dangerous-pattern deny-list —
ported as pure validators in core + a thin runner in windows.

### ADR-003 — Data compatibility is a hard contract
- **Profiles:** Python checksum = SHA-256 of
  `json.dumps(export(include_checksum=False), sort_keys=True)` with
  Python's default separators (`", "` / `": "`). serde_json's default
  output differs, so the Rust exporter must replicate Python's
  canonicalisation byte-for-byte (sorted keys + Python separators).
  Golden vectors: generate profile files + checksums with the Python
  app, assert Rust import verifies them, and vice versa. REG_BINARY
  values stay `{"__encoding__": "base64", "data": ...}`.
- **Presets:** same `*.preset.json` schema, same user folder
  (`%USERPROFILE%\Documents\WinSet\presets`), same hydration rules
  (simplified preset entries resolved against master settings).
- **History:** same DB path (`%LOCALAPPDATA%\WinSet\history.db`), same
  schema — rusqlite reads the Python-written DB directly; add tables
  only via additive migrations.
- **Settings data:** `settings.json` moves as-is (241 settings).
  Its schema is the contract; Rust types are derived from the real file.
- **Winget:** same export JSON schema, same TXT formats (both the
  `--version` and legacy `# AppName` shapes), same
  `winget_reinstall_log.txt`.

### ADR-004 — History via rusqlite (bundled SQLite)
`rusqlite` with `bundled` feature (compiles SQLite in; no system
dependency on the target). Same DB file as Python — zero migration
project, history survives the cutover.

### ADR-005 — Threads + channels, no async runtime
All long work (winget install batches, restore points, registry
batches) is blocking subprocess/IO work. `std::thread` +
`mpsc::channel` + GUI wake-up is sufficient and debuggable. Tokio
would add a runtime to manage for zero benefit here. Revisit only if
a future feature needs real async (it won't).

### ADR-006 — Release process: Cargo is the version source of truth
- **Version reboot (final):** on 2026-12-12 **all releases, drafts and
  tags were deleted** (10 releases incl. drafts `v0.0.6/v0.0.8-alpha`
  and 8 tag refs incl. the typo'd `v.0.0.1`). There are no surviving
  Python-era tags to collide with. Versioning restarts at
  `0.0.1-alpha` — as if the Rust app is what WinSet always was — then
  auto-increments +0.0.1 patch per release via the existing rule
  (latest release tag + patch; no releases → file version as-is).
- `Cargo.toml` `[workspace.package] version` is the source of truth
  from the first Rust commit, initialised to `0.0.1-alpha`.
  `src/version.py` is reset to `0.0.1-alpha` in the same commit that
  freezes Python, purely so the dead Python line also reads rebooted;
  it is deleted at cutover (ADR-007).
- `xtask` gains `bump`, `next-tag` (latest `gh release` tag + patch,
  same rule as today's `--compute-next-version`), and prints the exe
  path — porting `scripts/build_exe.py`'s logic, dropping PyInstaller.
- CI (`windows-latest`): `cargo build --release`, embed icon/version
  info via `build.rs` (`winresource`), upload `WinSet.exe`, publish
  prerelease directly (no draft). Auto-elevation behaviour is checked
  early in `main` exactly as today, including the sentinel loop-guard.

### ADR-007 — Same repo, Rust-native structure (decided 2026-12-12, revised)
One repo. The Rust rewrite is developed on a long-lived
**`rust-rewrite` branch** in this repo while `main` stays frozen at
the Python cleanup commit; the Phase-7 merge to `main` performs the
structure overhaul in one move. Target end-state layout:

```
Cargo.toml                  # workspace root (version = 0.0.1-alpha…)
Cargo.lock
rust-toolchain.toml
crates/winset-core/         # pure domain logic
crates/winset-windows/      # windows-crate platform layer
crates/winset-app/          # binary (eframe GUI, history, winget)
xtask/                      # bump / next-tag / release helpers
data/                       # settings.json + built-in presets (embedded)
docs/                       # this plan, ADRs, testing guide
.github/workflows/ci.yml    # cargo build+test on windows-latest
README.md                   # rewritten for the Rust app at cutover
```

Consequences, accepted deliberately:

- **Python is removed, not archived**, at cutover (Phase 7):
  `winset.py`, `src/**` (Python), `scripts/build_exe.py`,
  PyInstaller spec/workflow all deleted from HEAD. No `legacy/`
  folder in the Rust-native tree. The Python app remains recoverable
  forever from pre-cutover git history (commits are never rewritten).
- **No pushes to `main` between cleanup and cutover** — every push
  would make the old Python workflow publish a Python exe into the
  clean tag namespace. Rewrite work happens on `rust-rewrite`;
  divergence risk is nil because `main` is frozen (managed by
  cherry-picking fixes onto the branch if ever needed).
- Compatibility (ADR-003) is in-repo: golden fixtures are generated
  from the Python code on `main` during Phase 1 and live in
  `crates/**/tests/fixtures/` thereafter; formats freeze at cleanup.
- Both apps share on-disk data paths
  (`%LOCALAPPDATA%\WinSet\…`, `%USERPROFILE%\Documents\WinSet\presets`)
  so users can A/B the last Python build (from git history if ever
  rebuilt) and Rust builds on one machine.

## 7. Phased roadmap

Estimates are solo-developer, part-time-paced ranges. The GUI manual
tab is the long pole in every phase it touches.

### Phase 0 — Spikes & sign-off (3–5 days)
- egui spike: header bar + theme toggle + a virtualised list of the
  241 settings with expandable rows (slider/buttons/text controls),
  light+dark. Slint only if egui struggles (decision point D1).
- `windows` crate spike: read/write one registry value, `ShellExecuteW`
  relaunch, token elevation check.
- Exit criteria: spikes run on Windows; ADR-001/002 confirmed or revised.
- **Outcome (2026-12-12, on `rust-rewrite` branch):** spike implemented —
  egui Manual-tab prototype (header + theme toggle, search, expandable
  241-setting rows with slider/option/text controls, light+dark) and a
  `winset-windows` platform spike (elevation check/relaunch, registry
  DWORD read/write/delete, `AppsUseLightTheme` probe) against the
  `windows` 0.62 crate (note: its registry APIs return `WIN32_ERROR`,
  not `Result`). Verified: `cargo clippy` clean, Linux tests pass,
  full workspace type-checks for `x86_64-pc-windows-gnu`, `--probe`
  mode parses all 241 settings and correctly reports registry
  unsupported off-Windows. Windows execution is proven by the
  `Rust Spike` workflow on `windows-latest` (cargo test + build +
  `--probe` registry round-trip). Remaining Phase-0 item: human
  visual pass on the GUI (no display in the dev environment). ADR-001
  (egui) and ADR-002 (windows crate) stand.

### Phase 1 — Core domain + compatibility (1–2 weeks)
- `winset-core`: settings/loader, profile + checksum, presets,
  validators, theme palettes/preferences — ported from Python with the
  Python test fixtures as golden files (profile checksum vectors,
  preset hydration cases, validation allow/deny lists).
- Golden fixtures are generated from the Python code on `main` into
  the Rust test suites at the start of this phase and frozen (ADR-007).
- Exit criteria: Python-generated profiles/presets load and verify in
  Rust tests; Rust-exported profiles import in Python (local check).
- **Outcome (2026-12-12, `rust-rewrite` branch):** `winset-core`
  implemented — settings/loader (241 raw → **236** built settings,
  matching Python's loader exactly, incl. its skip rules), profile
  with Python-canonical JSON checksum (sorted keys, Python separators,
  `ensure_ascii` surrogate-pair escaping), preset parsing/hydration
  (rich + simplified shapes), validators ported 1:1 (registry paths,
  blocked paths, PowerShell allow-lists, service/GUID checks), theme
  palettes/preferences. Golden fixture generated by the Python app
  verifies in Rust and vice-versa: Rust re-export reproduces the
  identical checksum and the Python importer loads it (binary +
  non-ASCII values decode correctly). Findings locked into tests:
  Python's `disable_service()` command fails its own validator
  (`;` outside the allow-list — real app will issue two commands in
  Phase 2 instead), and the built-in battery preset's checksum is
  stale under Python's own algorithm (builtins were hand-edited;
  strict verification applies to profiles, not builtin presets).

### Phase 2 — Windows platform layer (1 week)
- Registry backend (typed values, key-path validation ported 1:1),
  PowerShell runner + service/power-plan helpers, restore points,
  elevation, OS-theme detection. In-memory fake backend for core tests.
- Exit criteria: core test suite green against both fake and real
  (CI windows) backends.
- **Outcome (2026-12-12, `rust-rewrite` branch):** implemented —
  `RegistryBackend` trait + in-memory fake in `winset-core::platform`
  (incl. bulk read/write defaults mirroring Python), typed
  `WindowsRegistry` in `winset-windows::registry` (all six value
  types, UTF-16/MULTI_SZ codecs, validation before every call, key
  exists, tree delete for probe cleanup), allow-listed
  `PowerShellRunner` (EncodedCommand, absolute path, piped-output
  threads, timeout with kill) with power-plan/service helpers —
  `disable_service` now issues two separate commands, fixing the
  Python latent bug found in Phase 1 — and system restore points via
  `Checkpoint-Computer`. Spike elevation/theme APIs retained and
  Hive unified on `winset-core`'s type. Verified: clippy clean,
  workspace tests green on Linux (fake backend), whole workspace
  type-checks for `x86_64-pc-windows-gnu`, and CI `cargo test`
  exercises the real registry round-trip for every value type.

### Phase 3 — History (2–3 days)
- rusqlite history store at the Python DB path; log/revert/prune parity.
- Exit criteria: Rust reads a Python-written `history.db`, appends,
  reverts; Python reads Rust-written rows.

### Phase 4 — GUI shell + Home/Presets/Manual (3–5 weeks)
- App frame: header (title/version/theme toggle), tabs, status bar,
  background-task plumbing.
- Home (quick actions), Presets (cards + custom preset wizard),
  Manual Configuration (search, 241 expandable setting rows, cached
  registry reads, apply/revert + history logging).
- Exit criteria: daily-driver parity for tweaking; settings apply and
  revert correctly on a Windows VM snapshot.

### Phase 5 — Winget Apps tab (1 week)
- Parser/formatter port, export (JSON + TXT), import (native JSON,
  filtered-temp subset, per-package TXT with progress + reinstall
  log), check/uncheck selection dialog grouped by source.
- Exit criteria: round-trip on a real machine (export → uninstall →
  import subset → verify), modelled on the Python test cases.

### Phase 6 — Import/export dialogs & polish (1 week)
- Profile import selection dialog, custom-preset two-step wizard,
  confirmations, tooltips, keyboard/search polish. Visual pass
  against the light/dark palettes.

### Phase 7 — Structure overhaul & CI cutover (3–5 days)
- Merge `rust-rewrite` → `main`: delete the Python tree from HEAD
  (`winset.py`, Python `src/`, `scripts/build_exe.py`, PyInstaller
  workflow), promote the Cargo workspace to the root layout in
  ADR-007, rewrite README for the Rust app.
- `cargo build --release` in CI, icon/version resources, `xtask`
  version/tag logic, publish-directly prereleases.
- Exit criteria: the merge push publishes **`v0.0.1-alpha`** (first
  Rust release, rebooted line) with no manual steps.
- **Outcome (2026-12-12):** cutover executed in commit
  `cutover: Rust-native main` — Python tree deleted from HEAD (no
  legacy folder; recoverable from git history), `.github/workflows/ci.yml`
  replaced with the Rust test→xtask-tag→build→publish workflow,
  spike workflow removed, README/CONTRIBUTING rewritten for Rust.

### Phase 8 — Parity QA & cutover (1–2 weeks)
- VM snapshot checklist (§11) executed against Python (pre-merge
  commit) and Rust side by side; fix deltas. Python survives only in
  git history — recoverable, but gone from HEAD and releases.
  **Total: roughly 8–13 weeks part-time.**
- **Outcome (2026-12-12):** automated parity evidence — core golden
  vectors (Python↔Rust profiles both directions), history schema
  round-trip test, Windows CI registry/power-plan tests, full app
  builds and probes on `windows-latest`. Remaining manual item: a
  human visual pass over the GUI in the published exe (no display in
  the development environment); the parity checklist below is
  otherwise the cutover record.

## 8. Testing strategy

- **Port, don't reinvent:** the 91 Python tests map to Rust unit tests
  in core (parsing, validators, checksum vectors, preset hydration,
  winget format round-trips, theme resolution) using the same fixture
  files. Platform-trait fakes replace the mock-registry fixtures.
- **Golden compatibility vectors** are the most important tests in the
  project: Python-generated profile/preset/history/winget files ↔ Rust.
- **Windows-gated integration tests** (`#[cfg(target_os = "windows")]`)
  run in CI: real registry round-trip under a test key, elevation
  check, restore-point creation (marked ignore locally where disruptive).
- **GUI:** extract view-model logic (search filtering, selection
  counts, toggle state) into core-adjacent testable structs; egui
  rendering itself gets a manual VM checklist, not screenshot tests.
- **Gates:** `cargo fmt --check`, `cargo clippy --all-targets` with
  warnings denied, `cargo test` in CI before any release build.

## 9. Risks & mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| GUI framework churn (egui API already moved `update`→`ui` in 0.37) | Rework during rewrite | Pin exact versions; Phase-0 spike validates the Manual tab before commitment |
| Checksum canonicalisation mismatch (Python vs serde_json separators) | Existing user profiles rejected | Golden vectors in Phase 1 are the exit gate; implement Python-style separators explicitly |
| Registry mistakes damage a system | User harm | Port validation 1:1, restore point before apply, history-log every write, VM QA before cutover |
| `windows` crate FFI verbosity/unsafe bugs | Crashes/UB | Confine unsafe to `winset-windows`, SAFETY comments, token/registry wrappers tested in CI |
| Scope creep: redesign while rewriting | Never ships | Parity checklist (§11) is the gate; polish is Phase 6+, after parity |
| Solo-maintainer bus factor mid-rewrite | Half-migrated repo | Phases are independently shippable; Python stays releasable until Phase 8 |
| Long-lived branch divergence / big-bang merge (ADR-007) | Painful cutover, lost fixes | `main` is frozen at cleanup so there is nothing to diverge from; phases merge incrementally into `rust-rewrite`; the Phase-7 tree move is mechanical (`git rm` Python paths, history preserved by git) |
| Unsigned exe SmartScreen friction | User friction (already true today) | Unchanged from PyInstaller builds; code-signing evaluated post-cutover |

## 10. Decisions

Recorded 2026-12-12:

- **D1. GUI framework — egui spike first.** Phase 0 prototypes the
  Manual tab in egui; Slint evaluated for a week only if egui struggles.
- **D2. Repo layout — same repo, Rust-native structure.** Work on the
  `rust-rewrite` branch; `main` frozen at cleanup; Phase-7 merge
  restructures the root (ADR-007).
- **D3. Cutover version — reboot (executed).** All releases, drafts
  and tags deleted 2026-12-12; versioning restarts at `0.0.1-alpha`
  and auto-increments +0.0.1 patch per release (ADR-006).
- **D4. Distribution — bare exe for now** (GitHub-release prerelease,
  as today). MSIX/NSIS + code signing deferred post-cutover.
- **D5. Python drop — at Phase-7 merge** Python is removed from HEAD
  entirely (no legacy folder); recoverable from git history only.

## 11. Parity checklist (cutover gate)

- [ ] All 241 settings load, display current values, apply, and revert
- [ ] History logs every Manual-tab change; revert works on Python-written rows and vice versa
- [ ] All 6 built-in presets apply; custom preset wizard creates + applies; user preset folder honoured
- [ ] Profile export→import round-trip; Python-exported profiles import in Rust (checksum verifies); Rust profiles import in Python
- [ ] Restore point created before preset/profile/winget imports
- [ ] Winget export (JSON+TXT), import (JSON native, filtered subset, TXT per-package), reinstall log, latest-by-default versions
- [ ] Always-admin relaunch with loop guard; failure path errors cleanly
- [ ] Light/dark: follows Windows on first run, toggle persists, both palettes legible everywhere
- [ ] CI: push → tests (Windows) → build → auto-incremented published prerelease with `WinSet.exe`
- [ ] README/quick-start updated; Python archived, not deleted

## 12. Module mapping (Python → Rust)

| Python today | Rust target |
|---|---|
| `winset.py` (admin relaunch, logging) | `winset-app/main.rs` |
| `src/models/setting.py` | `winset-core/settings.rs` |
| `src/models/profile.py` | `winset-core/profile.rs` |
| `src/core/setting_loader.py` | `winset-core/loader.rs` |
| `src/core/registry_handler.py` | `winset-windows/registry.rs` (+ validation in core) |
| `src/core/powershell_handler.py` | `winset-windows/powershell.rs` |
| `src/core/history_manager.py` | `winset-app/history.rs` (rusqlite) |
| `src/presets/preset_manager.py` | `winset-core/preset.rs` |
| `src/storage/exporter.py` / `importer.py` | `winset-core/profile.rs` |
| `src/utils/backup_manager.py` | `winset-windows/system.rs` |
| `src/apps/winget_manager.py` | `winset-app/winget.rs` |
| `src/gui/theme.py` | `winset-core/theme.rs` |
| `src/gui/main_window.py` (3,811 LOC) | `winset-app/app.rs` + `views/*` + `dialogs.rs` |
| `scripts/build_exe.py` | `xtask/` (bump/next-tag) + CI `cargo build` |
| `scripts/create_icon.py`, `generate_settings_resource.py` | `build.rs` resources / one-off data port, then retire |
