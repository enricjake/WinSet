# Contributing to WinSet

First off, thank you for considering contributing to WinSet! 🎉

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
pip install -r requirements.txt
python winset.py
```

## Building WinSet.exe (developers)

PyInstaller cannot cross-compile — it only builds for the host OS, so
`WinSet.exe` can only be produced on Windows:

- **On Windows:** `python scripts/build_exe.py` → `dist/WinSet.exe`
  (the script refuses to run on Linux/macOS rather than silently
  producing a useless host binary named `WinSet`)
- **Via GitHub Actions:** pushing to `main` (or manually dispatching
  the workflow) tests on `windows-latest`, builds the exe, and
  publishes a prerelease with the exe attached — no manual draft step

Release tags auto-increment by +0.0.1 patch on each CI release,
derived from the latest release tag (`scripts/build_exe.py
--compute-next-version`); `src/version.py` in the repo only changes
when you bump it yourself with `--bump-only patch`.
