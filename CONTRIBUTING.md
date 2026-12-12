# Contributing to WinSet

First off, thank you for considering contributing to WinSet!

## Code of Conduct

This project and everyone participating in it is governed by our Code of Conduct. By participating, you are expected to uphold this code.

## How Can I Contribute?

### 🐛 Reporting Bugs
- Check if the bug already exists in Issues
- Use the bug report template
- Include Windows version, steps to reproduce, and screenshots

### 💡 Suggesting Features
- Check if the feature already exists/suggested
- Use the feature request template
- Explain why this would be useful

### 🔧 Pull Requests
1. Fork the repository
2. Create a feature branch (`git checkout -b feature/AmazingFeature`)
3. Commit your changes (`git commit -m 'Add some AmazingFeature'`)
4. Push to the branch (`git push origin feature/AmazingFeature`)
5. Open a Pull Request

## Development Setup

1. Clone your fork
```bash
git clone https://github.com/enricjake/WinSet.git
cd WinSet
cargo run --release -p winset-app
```

Requirements: Windows + a Rust toolchain (`rustup`), and administrator
rights when running the app (it relaunches itself elevated).

## Building WinSet.exe (developers)

```bash
cargo build --release --workspace
# -> target/release/WinSet.exe
```

CI (`.github/workflows/ci.yml`, `windows-latest`) runs
`cargo test --workspace`, then derives the next release tag
(+0.0.1 patch) with `cargo run -p xtask -- next-tag <tags…>`, stamps
it into `Cargo.toml` via `xtask set-version`, builds, and publishes a
prerelease with `WinSet.exe` attached. To bump the in-repo version
yourself: `cargo run -p xtask -- bump patch`.

## Layout

- `crates/winset-core` — pure domain logic (settings, profiles, presets, validators, themes)
- `crates/winset-windows` — Windows platform layer (registry, PowerShell, restore points)
- `crates/winset-app` — the eframe GUI binary, history (rusqlite), Winget
- `xtask` — release/version automation
- `data/` — embedded settings + built-in presets
- `docs/RUST_REWRITE_PLAN.md` — the rewrite plan and architecture decisions
