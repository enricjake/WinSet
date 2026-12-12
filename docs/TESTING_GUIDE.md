# WinSet — Testing Guide (Rust)

How to build, test, and manually verify WinSet in its current Rust form.
Python/pytest/PyInstaller no longer apply; that era is preserved in git history.

> **Warning — the test suite is not read-only on Windows.**
> `winset-windows` tests and `--probe` create, read, and delete real values under
> `HKCU\Software\WinSet\*`. They clean up after themselves, but they do write to
> the live registry. Do not run them on a machine that must stay untouched, and
> never run the GUI apply flows on a primary machine without a Sandbox/VM.

---

## 1. Prerequisites

| Requirement | Notes |
| --- | --- |
| Windows 10 22H2+ / Windows 11 | Product is Windows-only. |
| Rust stable, `x86_64-pc-windows-msvc` | `rustup toolchain install stable --component rustfmt clippy` |
| MSVC Build Tools | Workload `Microsoft.VisualStudio.Workload.VCTools` **plus** Windows SDK. Needed for the linker and for `rusqlite`'s bundled C build. |
| PowerShell 7 | Not required to build, but the app's runner assumes `powershell.exe`. |
| `D:` or a second volume | Only for winget backup artifacts and large test data. |

Verify a working toolchain before anything else:

```powershell
cargo --version
rustc --version --verbose     # host: x86_64-pc-windows-msvc
```

If `cargo check` fails inside a dependency's *build script*, the linker is
missing — install the VCTools workload, not more Rust components.

---

## 2. Automated gate

These five commands must be green before a merge. CI runs the same set.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
cargo run -p winset-app -- --probe
```

Notes:

- `--probe` exits before the UAC relaunch in `main.rs`, so it is safe headless.
  It round-trips `ProbeDword` / `ProbeSz` and deletes
  `HKCU\Software\WinSet\RustPhase2Probe`.
- `cargo test --workspace` is the only suite CI's PR job needs; fmt, clippy,
  release build, and the probe were added in the Phase 0 gates.
- The release binary is `target/release/WinSet.exe`. The package is
  `winset-app`; there is no `winset-app.exe`.

### Data-compatibility assertions

`crates/winset-core/tests/compatibility.rs` is the contract guard. It must keep
reporting:

| Assertion | Expected |
| --- | --- |
| `settings.json` raw entries | 241 |
| Loaded settings | 236 |
| Categories | 10 |
| Golden profile re-export | byte-identical checksum (`profile_python_export.json`) |
| Built-in presets | all parse; `battery.preset.json` keeps its stale checksum unenforced |

Any failure here is a format break, not a test bug. Do not "fix" the battery
preset.

---

## 3. Disposable environment

The app writes the real registry and may create restore points, so verification
happens outside the primary machine.

1. Use a Windows Sandbox instance or a disposable VM snapshot.
2. Copy `target/release/WinSet.exe` into the environment.
3. Run elevated, accept UAC, confirm no console window and no duplicate window.
4. Apply one harmless setting (e.g. Developer Mode), verify with `regedit` or the
   History tab, then revert from History.
5. Discard the environment. Do not reuse it for a second session.

If the primary host has virtualization deliberately disabled, do not enable it
for QA; use a secondary machine's Sandbox instead.

---

## 4. Screenshot matrix

Capture before UI work starts and after each UI phase.

| Axis | Values |
| --- | --- |
| Window size | 900×600 (minimum), 1100×750 (default), maximized |
| Scaling | 100%, 150%, 200% |
| Theme | light, dark |
| Tabs | Home, Manual, Presets, Apps, History |

Store them outside the repo or in a git-ignored folder; do not commit large PNGs.

---

## 5. Manual QA checklist

Run in the Sandbox/VM, light and dark, at minimum and default size.

**Startup / shell**
- [ ] Unelevated launch raises UAC, parent exits, exactly one window remains
- [ ] Theme follows Windows on first run; toggle persists across restart
- [ ] Window is resizable; no control clipped at 900×600

**Manual tab**
- [ ] Search focus, filtering, expand/collapse behave
- [ ] Long names/descriptions wrap instead of clipping
- [ ] Apply per row changes the registry (spot-check `regedit` or History)
- [ ] A setting with no current value does **not** write the literal `"N/A"`
- [ ] Refresh after an external change does not leave a stale slider value

**Presets tab**
- [ ] Cards form a readable grid at 900px and 1100px, both themes
- [ ] Applying a preset writes the expected values
- [ ] Custom preset wizard: both steps complete, file lands in
      `%USERPROFILE%\Documents\WinSet\presets` and reappears after restart
- [ ] "Open presets folder" actually opens Explorer

**Profiles**
- [ ] Export → import round-trip, including non-ASCII and binary values
- [ ] Import selection dialog opens, groups, and closes via X, Esc, and Cancel

**History**
- [ ] Applied change appears with the correct old → new values
- [ ] Revert restores the previous value
- [ ] Reverting a value that did not previously exist deletes it
- [ ] Long values are readable (wrapped or in a detail pane)

**Apps (winget)**
- [ ] Export produces JSON/TXT; import selection dialog lists correct sources
- [ ] Large output does not hang the app (pipe draining)
- [ ] Reinstall log is written and opens

**Failure paths**
- [ ] Non-admin launch, registry access denied, winget missing, invalid profile,
      invalid value — each shows a message and does not silently no-op

**Keyboard**
- [ ] Tab order is sane; Esc closes every dialog; search focus shortcut works

---

## 6. Performance baseline

Record once per phase; no benchmark harness until a regression is suspected.

- Time to first frame
- Time to populate current values (236 synchronous reads in `WinSetApp::new`)
- Search keystroke latency
- Scroll smoothness at 236 rows
- Winget import progress responsiveness

---

## 7. Release gate

See `docs/STRATEGIC_PLAN.md` Appendix B. Summary: the five automated commands,
a Sandbox smoke run, the compatibility assertions, screenshots at both sizes,
and a CHANGELOG/release note entry. Merge to `main` only when all are true — a
`main` push publishes a prerelease.
