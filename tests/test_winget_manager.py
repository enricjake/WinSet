"""Tests for the Winget apps backup/restore feature (src/apps)."""

import json
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from src.apps.winget_manager import (  # noqa: E402
    WingetManager,
    WingetPackage,
    build_filtered_export,
    find_winget,
    format_installed_list,
    load_winget_export,
    parse_installed_list,
    parse_winget_export,
    without_versions,
)

FIXTURES = Path(__file__).resolve().parent / "fixtures"
FAKE_WINGET = "/fake/winget.exe"


def ok_runner(calls):
    """Fake subprocess runner: records argv, always succeeds."""

    def run(argv, timeout):
        calls.append(list(argv))
        # Emulate `winget export -o <path>`: create the output file.
        if len(argv) > 2 and argv[1] == "export":
            out = Path(argv[argv.index("-o") + 1])
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_text(
                (FIXTURES / "winget_export.json").read_text(encoding="utf-8"),
                encoding="utf-8",
            )
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    return run


def failing_package_runner(calls, fail_id):
    """Fake runner that fails installs for one package id."""

    def run(argv, timeout):
        calls.append(list(argv))
        if "install" in argv and fail_id in argv:
            return SimpleNamespace(
                returncode=2316632107, stdout="", stderr="No applicable installer"
            )
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    return run


# ── Parsing: winget export JSON ─────────────────────────────────────────────


def test_parse_export_fixture():
    packages = load_winget_export(FIXTURES / "winget_export.json")
    assert [(p.package_id, p.version, p.source) for p in packages] == [
        ("7zip.7zip", "26.06", "winget"),
        ("Git.Git", "2.56.1.2", "winget"),
        ("Microsoft.PowerShell", "7.7.1.0", "winget"),
        ("9NF8H0H7WMLT", "8.1.969.0", "msstore"),
    ]


def test_parse_export_without_versions():
    data = {
        "Sources": [
            {
                "Packages": [{"PackageIdentifier": "Git.Git"}],
                "SourceDetails": {"Name": "winget"},
            }
        ]
    }
    (pkg,) = parse_winget_export(data)
    assert pkg.version is None and pkg.source == "winget"


@pytest.mark.parametrize(
    "data", [{}, {"Sources": []}, {"Sources": "nope"}, {"Sources": None}]
)
def test_parse_export_requires_sources(data):
    # Mirrors ExportApps.ps1: aborts when no sources are present.
    with pytest.raises(ValueError, match="No sources"):
        parse_winget_export(data)


def test_load_export_invalid_json(tmp_path):
    bad = tmp_path / "winget_export.json"
    bad.write_text("{not json", encoding="utf-8")
    with pytest.raises(ValueError, match="Invalid JSON"):
        load_winget_export(bad)


# ── Parsing/formatting: installed_apps_with_ids.txt ─────────────────────────


def test_txt_round_trip_matches_exportapps_format():
    packages = load_winget_export(FIXTURES / "winget_export.json")
    text = format_installed_list(packages)
    assert text == (FIXTURES / "installed_apps_with_ids.txt").read_text(
        encoding="utf-8"
    )
    assert parse_installed_list(text) == packages


def test_parse_legacy_readme_format():
    # README.txt format: "<PackageID> # <AppName>" -- comment is a name,
    # not a source, and must be ignored on reinstall.
    packages = parse_installed_list(
        "Microsoft.Edge # Microsoft Edge\nGoogle.Chrome # Google Chrome\n"
    )
    assert packages == [
        WingetPackage("Microsoft.Edge"),
        WingetPackage("Google.Chrome"),
    ]


def test_parse_skips_blanks_and_comments():
    packages = parse_installed_list(
        "\n# full-line comment\nGit.Git --version 2.56.1.2  # winget\n\n"
    )
    assert packages == [WingetPackage("Git.Git", "2.56.1.2", "winget")]


@pytest.mark.parametrize(
    "line",
    [
        "Git.Git;Remove-Item --version 1",  # shell metachars
        "--force --version 1",  # flag smuggling as id
        "Git.Git --version 1; rm -rf",  # bad version token handled below
        "bad id with spaces --version 1",
    ],
)
def test_parse_rejects_unsafe_ids_or_versions(line):
    with pytest.raises(ValueError, match="Line 1"):
        parse_installed_list(line)


# ── Winget discovery ────────────────────────────────────────────────────────


def test_find_winget_missing(monkeypatch, tmp_path):
    monkeypatch.setattr("shutil.which", lambda name: None)
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path))
    assert find_winget() is None


def test_manager_unavailable_without_winget(tmp_path):
    manager = WingetManager(winget_path="")
    assert not manager.is_available
    result = manager.export_apps(tmp_path / "winget_export.json")
    assert not result.success and "winget was not found" in result.message


# ── Export ──────────────────────────────────────────────────────────────────


def test_export_writes_json_and_txt(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    out = tmp_path / "backup" / "winget_export.json"

    result = manager.export_apps(out, include_versions=True)

    assert result.success
    assert len(result.packages) == 4
    assert result.text_path == out.parent / "installed_apps_with_ids.txt"
    assert result.text_path.read_text(encoding="utf-8") == (
        FIXTURES / "installed_apps_with_ids.txt"
    ).read_text(encoding="utf-8")
    argv = calls[0]
    assert argv[0] == FAKE_WINGET and argv[1] == "export"
    assert "--include-versions" in argv


def test_export_without_versions_omits_flag(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    manager.export_apps(tmp_path / "winget_export.json", include_versions=False)
    assert "--include-versions" not in calls[0]


def test_export_default_omits_versions(tmp_path):
    # Versions are opt-in: a pinned backup may not restore on a newer
    # Windows version once Winget withdraws an old installer.
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    manager.export_apps(tmp_path / "winget_export.json")
    assert "--include-versions" not in calls[0]


def test_export_failure_propagates_exit_code(tmp_path):
    def run(argv, timeout):
        return SimpleNamespace(returncode=1, stdout="", stderr="boom")

    manager = WingetManager(winget_path=FAKE_WINGET, runner=run)
    result = manager.export_apps(tmp_path / "winget_export.json")
    assert not result.success
    assert "exit code 1" in result.message and "boom" in result.message


# ── Import ──────────────────────────────────────────────────────────────────


def test_import_json_uses_native_winget_import(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "winget_export.json"
    src.write_text(
        (FIXTURES / "winget_export.json").read_text(encoding="utf-8"),
        encoding="utf-8",
    )

    result = manager.import_apps(src)

    assert result.success
    assert len(result.succeeded) == 4 and not result.failed
    argv = calls[0]
    assert argv[1] == "import" and "-i" in argv
    assert "--accept-package-agreements" in argv
    assert "--accept-source-agreements" in argv
    # Default: install latest available, not the versions pinned in
    # the backup (they may be withdrawn/incompatible on newer Windows).
    assert "--ignore-versions" in argv


def test_import_json_pinned_versions_opt_in(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "winget_export.json"
    src.write_text(
        (FIXTURES / "winget_export.json").read_text(encoding="utf-8"),
        encoding="utf-8",
    )
    manager.import_apps(src, ignore_versions=False)
    assert "--ignore-versions" not in calls[0]


def test_import_json_ignore_versions_flag(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "winget_export.json"
    src.write_text(
        (FIXTURES / "winget_export.json").read_text(encoding="utf-8"),
        encoding="utf-8",
    )
    manager.import_apps(src, ignore_versions=True)
    assert "--ignore-versions" in calls[0]


def test_import_txt_installs_per_package_and_logs_failures(tmp_path):
    calls = []
    manager = WingetManager(
        winget_path=FAKE_WINGET,
        runner=failing_package_runner(calls, "Git.Git"),
    )
    src = tmp_path / "installed_apps_with_ids.txt"
    src.write_text(
        (FIXTURES / "installed_apps_with_ids.txt").read_text(encoding="utf-8"),
        encoding="utf-8",
    )

    progress = []
    result = manager.import_apps(
        src, progress_callback=lambda i, t, p: progress.append((i, t, p.package_id))
    )

    assert not result.success
    assert [p.package_id for p in result.succeeded] == [
        "7zip.7zip",
        "Microsoft.PowerShell",
        "9NF8H0H7WMLT",
    ]
    assert [p.package_id for p, _ in result.failed] == ["Git.Git"]
    assert progress[0] == (1, 4, "7zip.7zip") and progress[-1][0] == 4

    # Reinstall log sits beside the list and names the failure.
    assert result.log_path == tmp_path / "winget_reinstall_log.txt"
    log = result.log_path.read_text(encoding="utf-8")
    assert "Git.Git" in log and "No applicable installer" in log

    # Per-package argv: by default no pinned --version is passed
    # (latest is installed); the source is still passed through.
    git_argv = next(a for a in calls if "Git.Git" in a)
    assert git_argv[1] == "install"
    assert "--version" not in git_argv and "2.56.1.2" not in git_argv
    store_argv = next(a for a in calls if "9NF8H0H7WMLT" in a)
    assert "--source" in store_argv and "msstore" in store_argv


def test_import_txt_pinned_versions_opt_in(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "list.txt"
    src.write_text("Git.Git --version 2.56.1.2  # winget\n", encoding="utf-8")

    result = manager.import_apps(src, ignore_versions=False)

    assert result.success
    assert "--version" in calls[0] and "2.56.1.2" in calls[0]


def test_import_txt_all_success_log(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "list.txt"
    src.write_text("Git.Git --version 2.56.1.2  # winget\n", encoding="utf-8")

    result = manager.import_apps(src)

    assert result.success and len(result.succeeded) == 1
    assert "successfully" in result.log_path.read_text(encoding="utf-8")


def test_import_missing_and_unsupported_files(tmp_path):
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner([]))
    assert not manager.import_apps(tmp_path / "nope.json").success

    weird = tmp_path / "list.csv"
    weird.write_text("Git.Git\n", encoding="utf-8")
    result = manager.import_apps(weird)
    assert not result.success and "Unsupported" in result.message


def test_import_txt_empty_is_error(tmp_path):
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner([]))
    src = tmp_path / "empty.txt"
    src.write_text("# nothing here\n", encoding="utf-8")
    result = manager.import_apps(src)
    assert not result.success and "No packages" in result.message


def test_no_shell_ever_used(tmp_path):
    # A hostile id in the list must be rejected at parse time, before
    # any runner invocation.
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "evil.txt"
    src.write_text("Git.Git & echo pwned\n", encoding="utf-8")
    result = manager.import_apps(src)
    assert not result.success
    assert calls == []


# ── Selection (check/uncheck) and version stripping ─────────────────────────


def test_without_versions_drops_pins_keeps_source():
    pkgs = load_winget_export(FIXTURES / "winget_export.json")
    stripped = without_versions(pkgs)
    assert all(p.version is None for p in stripped)
    assert [p.package_id for p in stripped] == [p.package_id for p in pkgs]
    assert [p.source for p in stripped] == [p.source for p in pkgs]
    # Originals untouched (frozen dataclasses).
    assert pkgs[0].version == "26.06"


def test_build_filtered_export_subset_and_strip_versions():
    data = json.loads((FIXTURES / "winget_export.json").read_text(encoding="utf-8"))
    selected = [
        WingetPackage("Git.Git", "2.56.1.2", "winget"),
        WingetPackage("9NF8H0H7WMLT", "8.1.969.0", "msstore"),
    ]
    filtered = build_filtered_export(data, selected, ignore_versions=True)

    packages = parse_winget_export(filtered)
    assert [(p.package_id, p.version, p.source) for p in packages] == [
        ("Git.Git", None, "winget"),
        ("9NF8H0H7WMLT", None, "msstore"),
    ]
    # SourceDetails preserved per source; original document untouched.
    assert filtered["Sources"][1]["SourceDetails"]["Name"] == "msstore"
    assert len(parse_winget_export(data)) == 4


def test_import_json_subset_uses_filtered_temp_file(tmp_path):
    seen = {}

    def run(argv, timeout):
        import_path = Path(argv[argv.index("-i") + 1])
        seen["path"] = import_path
        seen["data"] = json.loads(import_path.read_text(encoding="utf-8"))
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    manager = WingetManager(winget_path=FAKE_WINGET, runner=run)
    src = tmp_path / "winget_export.json"
    original = (FIXTURES / "winget_export.json").read_text(encoding="utf-8")
    src.write_text(original, encoding="utf-8")

    selected = [
        WingetPackage("9NF8H0H7WMLT", "8.1.969.0", "msstore"),
        WingetPackage("Git.Git", "2.56.1.2", "winget"),
    ]
    result = manager.import_apps(src, packages=selected)

    assert result.success
    # Succeeded follows file order, not selection order.
    assert [p.package_id for p in result.succeeded] == [
        "Git.Git",
        "9NF8H0H7WMLT",
    ]
    imported = parse_winget_export(seen["data"])
    assert [p.package_id for p in imported] == ["Git.Git", "9NF8H0H7WMLT"]
    assert all(p.version is None for p in imported)  # versions stripped
    # Temp file cleaned up; user's file untouched.
    assert not seen["path"].exists()
    assert src.read_text(encoding="utf-8") == original


def test_import_json_full_selection_uses_original_file(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "winget_export.json"
    src.write_text(
        (FIXTURES / "winget_export.json").read_text(encoding="utf-8"),
        encoding="utf-8",
    )
    all_pkgs = load_winget_export(src)
    result = manager.import_apps(src, packages=all_pkgs)
    assert result.success and len(result.succeeded) == 4
    assert calls[0][calls[0].index("-i") + 1] == str(src)


def test_import_txt_subset_only_installs_selected(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "installed_apps_with_ids.txt"
    src.write_text(
        (FIXTURES / "installed_apps_with_ids.txt").read_text(encoding="utf-8"),
        encoding="utf-8",
    )
    selected = [WingetPackage("Git.Git", "2.56.1.2", "winget")]

    result = manager.import_apps(src, packages=selected)

    assert result.success
    assert [p.package_id for p in result.succeeded] == ["Git.Git"]
    assert len(calls) == 1 and "Git.Git" in calls[0]


def test_import_empty_selection_is_error(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "list.txt"
    src.write_text("Git.Git\n", encoding="utf-8")

    result = manager.import_apps(src, packages=[])

    assert not result.success and "No packages selected" in result.message
    assert calls == []


def test_import_selection_not_in_file_is_error(tmp_path):
    calls = []
    manager = WingetManager(winget_path=FAKE_WINGET, runner=ok_runner(calls))
    src = tmp_path / "list.txt"
    src.write_text("Git.Git\n", encoding="utf-8")

    result = manager.import_apps(
        src, packages=[WingetPackage("Nope.Nope", source="winget")]
    )

    assert not result.success and "None of the selected" in result.message
    assert calls == []


def test_fixture_json_is_valid_json():
    data = json.loads((FIXTURES / "winget_export.json").read_text(encoding="utf-8"))
    assert data["WinGetVersion"]
