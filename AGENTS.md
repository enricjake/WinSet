# AGENTS.md

WinSet is a Windows-only Rust workspace that reads/writes the real registry. The Python/Tkinter app was deleted from `HEAD` at cutover and is recoverable from git history. Start with `docs/HISTORY.md` (handover log, known issues, hard-won API facts) and `docs/RUST_REWRITE_PLAN.md` (architecture and data-format contracts).

## Commands

```powershell
cargo test --workspace
cargo test -p winset-core --test compatibility                 # Python golden vectors
cargo test -p winset-core python_profile_verifies_and_parses    # single test by name
cargo run -p winset-app -- --probe                              # headless smoke; touches HKCU\Software\WinSet\RustPhase2Probe
cargo run --release -p winset-app                               # GUI: relaunches elevated (parent exits), applies real changes
cargo build --release --workspace                               # -> target/release/WinSet.exe
cargo run -q -p xtask -- bump patch|minor|major
cargo run -q -p xtask -- next-tag [vX.Y.Z ...]
cargo run -q -p xtask -- set-version X.Y.Z[-sfx]
```

- The package is `winset-app` but the binary is `WinSet.exe` (`[[bin]] name = "WinSet"`); don't look for `winset-app.exe`.
- CI's test job runs only `cargo test --workspace`; there is no fmt/clippy/typecheck gate. Tests are **not read-only** on Windows: `winset-windows` tests write and delete real values under `HKCU\Software\WinSet\*`, and `--probe` does the same. Don't run them when the machine must not be modified.
- On a non-Windows host, `cargo check -p winset-core -p winset-windows --target x86_64-pc-windows-gnu` type-checks the Windows code; `winset-app` cannot cross-build because `rusqlite` `bundled` needs a MinGW C compiler.

## Workspace layout

- `crates/winset-core` — pure domain logic: settings parsing, profile checksum, presets, theme, validators, plus the `RegistryBackend` trait and `MemoryRegistry` fake. No FFI, no GUI; keep it OS-independent.
- `crates/winset-windows` — all Win32/`unsafe`: typed registry backend, allow-listed PowerShell runner, restore points, elevation, OS-theme probe. Non-Windows builds compile `Unsupported` stubs.
- `crates/winset-app` — eframe GUI binary, rusqlite history, winget. `app.rs` owns state/shell; views are `manual.rs`, `presets_view.rs`, `winget_view.rs`, `history_view.rs`, `wizard.rs`.
- `data/` — product data: `settings.json` plus six built-in presets, embedded with `include_str!`; edits require a rebuild. History DB is `%LOCALAPPDATA%\WinSet\history.db` (schema in `winset-app/src/history.rs`); user presets are `%USERPROFILE%\Documents\WinSet\presets`.
- `xtask` — version/tag automation only.

## Contracts that are easy to break

- Profile checksums are SHA-256 over Python-canonical JSON (`python_canonical_json` in `winset-core/src/profile.rs`: sorted keys, `", "` / `": "` separators, `ensure_ascii` surrogate escaping). Do not replace with `serde_json` defaults. Golden fixture: `crates/winset-core/tests/fixtures/profile_python_export.json`.
- Preset checksums are not enforced (`Preset::from_value` ignores them); `battery.preset.json` deliberately fails its own stale checksum. Strict verification applies to profiles only — don't "fix" the battery preset.
- `data/settings.json` has 241 raw entries but loads 236 settings (4 info-only entries plus 1 missing name/hive/key are skipped, matching the Python loader). `tests/compatibility.rs` asserts 241 raw / 236 loaded / 10 categories.
- Setting IDs are `safe_id(display name)` (lowercase, non `[a-z0-9_]` becomes `_`). Renaming a setting changes its ID and breaks existing profiles and history references.
- `winset-core/src/validate.rs` is a 1:1 port of Python security controls (blocked registry paths, PowerShell allow/deny lists, critical services). Don't loosen patterns. The PowerShell character allow-list rejects `;`, so service disabling issues two commands.
- On-disk formats and paths are shared with the Python era: profile schema/checksum, history schema, winget JSON/TXT, `%LOCALAPPDATA%\WinSet\ui_settings.json`. Schema changes must be additive.

## Toolchain quirks

- eframe/egui 0.37: implement `eframe::App::ui(&mut self, ui, frame)` (not `update`), use `eframe::Panel::top/bottom` (not `TopBottomPanel`), and return `Box::new(|cc| Ok(...))` from `run_native`.
- `windows` crate 0.62: registry APIs return `WIN32_ERROR`, not `Result`; route through `win::check`. Keep `unsafe` inside `winset-windows` with SAFETY comments.
- `rusqlite` uses `bundled`; Windows MSVC is the verified build. `build.rs` (Windows only) embeds `docs/icon.ico` and the crate version.

## Release and git gotchas

- `[workspace.package] version` in root `Cargo.toml` is the version source; change it with `xtask`, not by hand.
- Every push to `main`, including docs-only commits, runs tests, computes the next tag (+0.0.1 patch from the latest release), stamps that version into the build, and publishes a prerelease with `WinSet.exe`. Add `[skip ci]` to docs-only commit subjects. Don't push to `main` casually; a PR runs tests only.
- CI never commits the stamped version back, so `main`'s `Cargo.toml` does not track the latest release tag.
- `.gitignore` has a blanket `*.txt` with only `tests/fixtures/*.txt` re-included. New `.txt` fixtures elsewhere are silently ignored; verify with `git check-ignore -v`.

## Known issues and stale docs

- The Presets tab layout is broken (`presets_view.rs::preset_cards`) and the UI has never had a human QA pass; see `docs/HISTORY.md` §7 before restyling or treating visuals as new regressions.
- `docs/TESTING_GUIDE.md` still describes Python/pytest/PyInstaller and is stale. `docs/RUST_REWRITE_PLAN.md`'s opening "No Rust code exists yet" is historical; its ADRs still apply. `CHANGELOG.md` references the removed Python build script.
- `docs/registry_keys.md` is an 87 KB Python-era reference; grep it instead of reading it whole.
