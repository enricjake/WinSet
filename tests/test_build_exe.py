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
