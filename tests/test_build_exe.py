"""Tests for scripts/build_exe.py platform guard and output naming.

PyInstaller cannot cross-compile, so building on Linux/macOS produces
a host binary (e.g. an ELF named ``WinSet``), not ``WinSet.exe``. The
script must refuse early on non-Windows hosts instead of cleaning
dist/ and then claiming a WinSet.exe was produced.
"""

import importlib.util
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

_SCRIPT = Path(__file__).resolve().parent.parent / "scripts" / "build_exe.py"
_spec = importlib.util.spec_from_file_location("build_exe", _SCRIPT)
build_exe = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(build_exe)


@pytest.mark.parametrize(
    "platform,expected",
    [("win32", "WinSet.exe"), ("linux", "WinSet"), ("darwin", "WinSet")],
)
def test_expected_executable_name(platform, expected):
    assert build_exe.expected_executable_name(platform) == expected


def test_check_build_platform_allows_windows():
    assert build_exe.check_build_platform("win32") is None


@pytest.mark.parametrize("platform", ["linux", "darwin"])
def test_check_build_platform_rejects_non_windows(platform):
    error = build_exe.check_build_platform(platform)
    assert error is not None
    assert "can only be built on Windows" in error
    assert "PyInstaller does not cross-compile" in error
    assert "windows-latest" in error


def test_main_entrypoint_refuses_on_this_host():
    """Running the script here must exit 1 before touching dist/.

    Only asserted on non-Windows hosts (on Windows it would really
    invoke PyInstaller, which is out of scope for a unit test).
    """
    if sys.platform == "win32":
        pytest.skip("Windows host: would invoke a real PyInstaller build")
    import subprocess

    before = (
        sorted(p.name for p in (Path(__file__).parent.parent / "dist").iterdir())
        if (Path(__file__).parent.parent / "dist").exists()
        else None
    )
    result = subprocess.run(
        [sys.executable, str(_SCRIPT)],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 1
    assert "can only be built on Windows" in result.stdout
    after = (
        sorted(p.name for p in (Path(__file__).parent.parent / "dist").iterdir())
        if (Path(__file__).parent.parent / "dist").exists()
        else None
    )
    assert after == before


# ── Version auto-increment ──────────────────────────────────────────────────


@pytest.mark.parametrize(
    "version,part,expected",
    [
        ("0.0.6-alpha", "patch", "0.0.7-alpha"),
        ("0.0.6-alpha", "minor", "0.1.0-alpha"),
        ("0.0.6-alpha", "major", "1.0.0-alpha"),
        ("1.2.3", "patch", "1.2.4"),
        ("v1.2.3", "patch", "1.2.4"),
    ],
)
def test_bump_version(version, part, expected):
    assert build_exe.bump_version(version, part) == expected


@pytest.mark.parametrize("bad", ["", "1.2", "1.2.3.4", "alpha", "1.x.3"])
def test_parse_version_rejects_malformed(bad):
    with pytest.raises(ValueError):
        build_exe.parse_version(bad)


def test_latest_version_picks_highest_semver_ignores_junk():
    tags = ["v0.0.5-alpha", "unrelated", "v0.0.6-alpha", "v0.0.4", ""]
    assert build_exe.latest_version(tags) == "0.0.6-alpha"
    assert build_exe.latest_version([]) is None
    assert build_exe.latest_version(None) is None


@pytest.mark.parametrize(
    "current,tags,expected",
    [
        # No releases yet -> file version as-is.
        ("0.0.6-alpha", [], "0.0.6-alpha"),
        # Latest tag == file version -> auto-increment +0.0.1 patch.
        ("0.0.6-alpha", ["v0.0.6-alpha"], "0.0.7-alpha"),
        # Latest tag ahead of file (CI drafts not yet in version.py).
        ("0.0.6-alpha", ["v0.0.5-alpha", "v0.0.9-alpha"], "0.0.10-alpha"),
        # File manually bumped ahead of latest tag -> keep file version.
        ("0.0.7-alpha", ["v0.0.6-alpha"], "0.0.7-alpha"),
    ],
)
def test_next_release_version(current, tags, expected):
    assert build_exe.next_release_version(current, tags) == expected


def test_write_and_bump_version_file(tmp_path):
    version_file = tmp_path / "version.py"
    version_file.write_text(
        '# PATCH (6): comment\nVERSION = "0.0.6-alpha"\n', encoding="utf-8"
    )
    assert build_exe.bump_version_file("patch", version_file) == "0.0.7-alpha"
    text = version_file.read_text(encoding="utf-8")
    assert 'VERSION = "0.0.7-alpha"' in text
    assert "# PATCH (7): comment" in text
    assert build_exe.read_current_version(version_file) == "0.0.7-alpha"
    with pytest.raises(ValueError):
        build_exe.write_version("not-a-version", version_file)


def test_compute_next_version_cli(capsys):
    assert build_exe.main(["--compute-next-version", "v0.0.6-alpha"]) == 0
    assert capsys.readouterr().out.strip() == build_exe.next_release_version(
        build_exe.read_current_version(), ["v0.0.6-alpha"]
    )
