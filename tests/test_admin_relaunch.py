"""Tests for the always-admin startup behaviour in winset.py.

WinSet must relaunch itself elevated automatically when started
without administrator privileges — without its old in-app
confirmation prompt — and must not loop relaunching if the elevated
copy somehow still is not an administrator.
"""

import importlib.util
import sys
from pathlib import Path

import pytest

PROJECT_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(PROJECT_ROOT))

_spec = importlib.util.spec_from_file_location(
    "winset_entrypoint", PROJECT_ROOT / "winset.py"
)
winset_app = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(winset_app)


class FakeRoot:
    """Stand-in Tk root recording lifecycle calls."""

    instances = []

    def __init__(self):
        self.withdrawn = False
        self.destroyed = False
        FakeRoot.instances.append(self)

    def withdraw(self):
        self.withdrawn = True

    def destroy(self):
        self.destroyed = True


@pytest.fixture()
def fake_tk(monkeypatch):
    FakeRoot.instances = []
    monkeypatch.setattr(winset_app.tk, "Tk", FakeRoot)
    return FakeRoot


@pytest.fixture()
def messagebox_spy(monkeypatch):
    calls = {"askyesno": [], "showerror": []}

    def fake_askyesno(*args, **kwargs):
        calls["askyesno"].append((args, kwargs))
        return True

    def fake_showerror(*args, **kwargs):
        calls["showerror"].append((args, kwargs))

    monkeypatch.setattr(winset_app.messagebox, "askyesno", fake_askyesno)
    monkeypatch.setattr(winset_app.messagebox, "showerror", fake_showerror)
    return calls


def test_relaunch_as_admin_uses_runas_with_sentinel(monkeypatch):
    calls = {}

    class FakeShell32:
        def ShellExecuteW(self, hwnd, verb, file, params, cwd, show):
            calls.update(
                hwnd=hwnd, verb=verb, file=file, params=params, cwd=cwd, show=show
            )
            return 42

    class FakeWindll:
        shell32 = FakeShell32()

    monkeypatch.setattr(winset_app, "get_executable_path", lambda: "C:\\WinSet.exe")
    monkeypatch.setattr(winset_app.ctypes, "windll", FakeWindll(), raising=False)
    monkeypatch.setattr(sys, "argv", ["C:\\WinSet.exe", "--some-arg"])

    result = winset_app.relaunch_as_admin()

    assert result == 42
    assert calls["verb"] == "runas"
    assert calls["file"] == "C:\\WinSet.exe"
    assert calls["params"].endswith(winset_app.ELEVATED_SENTINEL)
    assert "--some-arg" in calls["params"]


def test_main_relaunches_without_prompt_when_not_admin(
    monkeypatch, fake_tk, messagebox_spy
):
    calls = []
    monkeypatch.setattr(winset_app, "check_admin", lambda: False)
    monkeypatch.setattr(winset_app, "relaunch_as_admin", lambda: calls.append(1) or 42)
    monkeypatch.setattr(sys, "argv", ["WinSet.exe"])

    with pytest.raises(SystemExit) as exc:
        winset_app.main()

    assert exc.value.code == 0
    assert calls == [1]
    # The whole point: no in-app confirmation prompt any more.
    assert messagebox_spy["askyesno"] == []
    assert messagebox_spy["showerror"] == []
    assert FakeRoot.instances[0].destroyed


def test_main_elevation_failure_shows_error_and_exits_1(
    monkeypatch, fake_tk, messagebox_spy
):
    monkeypatch.setattr(winset_app, "check_admin", lambda: False)
    monkeypatch.setattr(winset_app, "relaunch_as_admin", lambda: 5)
    monkeypatch.setattr(sys, "argv", ["WinSet.exe"])

    with pytest.raises(SystemExit) as exc:
        winset_app.main()

    assert exc.value.code == 1
    assert messagebox_spy["askyesno"] == []
    assert len(messagebox_spy["showerror"]) == 1


def test_main_loop_guard_when_still_not_admin(monkeypatch, fake_tk, messagebox_spy):
    calls = []
    monkeypatch.setattr(winset_app, "check_admin", lambda: False)
    monkeypatch.setattr(winset_app, "relaunch_as_admin", lambda: calls.append(1) or 42)
    monkeypatch.setattr(sys, "argv", ["WinSet.exe", winset_app.ELEVATED_SENTINEL])

    with pytest.raises(SystemExit) as exc:
        winset_app.main()

    assert exc.value.code == 1
    assert calls == []  # must not relaunch a second time
    assert len(messagebox_spy["showerror"]) == 1
