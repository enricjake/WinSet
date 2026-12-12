"""
Winget application backup/restore for WinSet.

Ports the standalone procedure from ``RegistryTweaks/Winget Backup Apps``
(``ExportApps.ps1`` + its README) into WinSet:

Export (was ``ExportApps.ps1``):
    ``winget export -o winget_export.json`` (``--include-versions`` is
    opt-in only: pinned versions may no longer exist, or may be
    incompatible, when restored onto a newer Windows version)
    then derive a human-readable ``installed_apps_with_ids.txt`` next to
    the JSON, one line per package::

        7zip.7zip --version 26.06  # winget
        9NF8H0H7WMLT --version 8.1.969.0  # msstore

Import (described in the folder's README, script not included there):
    * ``.json`` files are restored natively with
      ``winget import -i <file> --accept-package-agreements
      --accept-source-agreements``. By default the latest available
      version of each app is installed (``--ignore-versions``), so a
      backup stays restorable on a newer Windows version; callers may
      opt back into pinned versions. A subset selection is imported
      via a temporary filtered export file.
    * ``.txt`` lists (both the ``--version`` format above and the older
      ``<PackageID> # <AppName>`` format from the README) are installed
      one package at a time with ``winget install``, and every failure
      is written to ``winget_reinstall_log.txt`` beside the list.

Security notes:
    * ``winget`` is executed with an argv list and ``shell=False`` --
      never through a shell or an interpolated command string.
    * Package identifiers and versions are validated against a strict
      allow-list before they are placed into an argv, so a crafted
      list file cannot smuggle extra flags or shell syntax in.
"""

import copy
import json
import re
import shutil
import subprocess  # nosec B404 - argv is built by us, shell=False
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, List, Mapping, Optional, Sequence, Set, Tuple

# A winget package identifier: dotted publisher/name segments, or a
# bare Microsoft Store product id (e.g. "9NF8H0H7WMLT"). Must not start
# with "-" (that would be parsed as a flag by winget).
_PACKAGE_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+\-]*$")
# Versions look like "26.06", "1.30.320.0", "162.0-1", "14.52.37029.0".
_VERSION_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9.+\-]*$")
# Sources winget knows how to address with --source.
_KNOWN_SOURCES = ("winget", "msstore")

MAX_PACKAGE_ID_LENGTH = 128
MAX_VERSION_LENGTH = 64

# Filenames produced next to the export/import files, matching the
# original PowerShell procedure.
INSTALLED_LIST_FILENAME = "installed_apps_with_ids.txt"
REINSTALL_LOG_FILENAME = "winget_reinstall_log.txt"

# Runner protocol: callable(argv, timeout) -> object with
# .returncode/.stdout/.stderr (subprocess.CompletedProcess shape).
Runner = Callable[[Sequence[str], float], Any]


def _validate_package_id(package_id: str) -> str:
    """Return ``package_id`` stripped, or raise ValueError if unsafe."""
    package_id = package_id.strip()
    if not package_id or len(package_id) > MAX_PACKAGE_ID_LENGTH:
        raise ValueError(f"Invalid package identifier: {package_id!r}")
    if not _PACKAGE_ID_RE.match(package_id):
        raise ValueError(f"Invalid package identifier: {package_id!r}")
    return package_id


def _validate_version(version: Optional[str]) -> Optional[str]:
    """Return ``version`` stripped (or None), rejecting unsafe values."""
    if version is None:
        return None
    version = version.strip()
    if not version:
        return None
    if len(version) > MAX_VERSION_LENGTH or not _VERSION_RE.match(version):
        raise ValueError(f"Invalid package version: {version!r}")
    return version


@dataclass(frozen=True)
class WingetPackage:
    """One package captured by a winget export.

    Attributes:
        package_id: Winget PackageIdentifier (e.g. "Git.Git") or a
            Microsoft Store product id (e.g. "9NF8H0H7WMLT").
        version: Installed/pinned version, or None when the export or
            list did not pin one (restore then installs the latest).
        source: Source name from the export ("winget"/"msstore"), or
            None for legacy text lists whose ``#`` comment is an app
            name rather than a source.
    """

    package_id: str
    version: Optional[str] = None
    source: Optional[str] = None

    def __post_init__(self) -> None:
        # frozen dataclass: normalize via object.__setattr__
        object.__setattr__(self, "package_id", _validate_package_id(self.package_id))
        object.__setattr__(self, "version", _validate_version(self.version))
        if self.source is not None:
            source = self.source.strip().lower() or None
            object.__setattr__(self, "source", source)


def parse_winget_export(data: Mapping[str, Any]) -> List[WingetPackage]:
    """Parse a decoded ``winget export`` JSON document.

    Mirrors ``ExportApps.ps1``: iterates ``Sources[].Packages[]`` and
    stamps each package with its source's ``SourceDetails.Name``.

    Raises:
        ValueError: if ``Sources`` is missing/not a list, or any
            package entry is malformed.
    """
    sources = data.get("Sources")
    if not isinstance(sources, list) or not sources:
        raise ValueError("No sources found in winget export file.")

    packages: List[WingetPackage] = []
    for source in sources:
        if not isinstance(source, Mapping):
            raise ValueError("Malformed source entry in winget export file.")
        details = source.get("SourceDetails") or {}
        source_name = details.get("Name") if isinstance(details, Mapping) else None
        for entry in source.get("Packages") or []:
            if not isinstance(entry, Mapping) or not entry.get("PackageIdentifier"):
                raise ValueError("Malformed package entry in winget export file.")
            packages.append(
                WingetPackage(
                    package_id=str(entry["PackageIdentifier"]),
                    version=entry.get("Version"),
                    source=source_name,
                )
            )
    return packages


def _load_export_data(path: Path) -> Mapping[str, Any]:
    """Load a ``winget export`` JSON file as raw data."""
    with path.open("r", encoding="utf-8") as f:
        try:
            data = json.load(f)
        except json.JSONDecodeError as e:
            raise ValueError(f"Invalid JSON in {path.name}: {e}") from e
    if not isinstance(data, Mapping):
        raise ValueError(f"Invalid winget export file: {path.name}")
    return data


def load_winget_export(path: Path) -> List[WingetPackage]:
    """Load and parse a ``winget export`` JSON file from disk."""
    return parse_winget_export(_load_export_data(path))


def _package_key(pkg: WingetPackage) -> Tuple[str, Optional[str]]:
    """Identity key used to match a package against an export entry."""
    return (pkg.package_id, pkg.source)


def without_versions(
    packages: Sequence[WingetPackage],
) -> List[WingetPackage]:
    """Return copies of ``packages`` with pinned versions removed.

    Restoring with versions stripped installs the latest available
    version of each app, which stays compatible when the backup is
    restored onto a newer Windows version (an exact pinned version
    may have been withdrawn from the Winget repo since the backup).
    """
    return [
        WingetPackage(package_id=pkg.package_id, source=pkg.source) for pkg in packages
    ]


def build_filtered_export(
    data: Mapping[str, Any],
    selected: Sequence[WingetPackage],
    ignore_versions: bool = False,
) -> dict:
    """Build a new export document containing only ``selected`` packages.

    Matching is by (PackageIdentifier, source) against the raw
    document, so each source's ``SourceDetails`` are preserved exactly
    as ``winget export`` wrote them; sources left with no packages are
    dropped. When ``ignore_versions`` is set, ``Version`` entries are
    stripped as well (the caller also passes ``--ignore-versions``).

    Raises:
        ValueError: if the document has no usable ``Sources``.
    """
    wanted: Set[Tuple[str, Optional[str]]] = {_package_key(p) for p in selected}
    sources = data.get("Sources")
    if not isinstance(sources, list) or not sources:
        raise ValueError("No sources found in winget export file.")

    filtered_sources = []
    for source in sources:
        if not isinstance(source, Mapping):
            continue
        details = source.get("SourceDetails") or {}
        source_name = details.get("Name") if isinstance(details, Mapping) else None
        kept = []
        for entry in source.get("Packages") or []:
            if not isinstance(entry, Mapping):
                continue
            identifier = entry.get("PackageIdentifier")
            if (identifier, source_name) not in wanted:
                continue
            new_entry = dict(entry)
            if ignore_versions:
                new_entry.pop("Version", None)
            kept.append(new_entry)
        if kept:
            new_source = copy.deepcopy(dict(source))
            new_source["Packages"] = kept
            filtered_sources.append(new_source)

    result = copy.deepcopy(dict(data))
    result["Sources"] = filtered_sources
    return result


def format_installed_list(packages: Sequence[WingetPackage]) -> str:
    """Render packages in the ``installed_apps_with_ids.txt`` format.

    Each line is ``<id> --version <version>  # <source>`` (the
    ``--version``/comment parts are omitted when unknown), exactly as
    produced by ``ExportApps.ps1``.
    """
    lines = []
    for pkg in packages:
        line = pkg.package_id
        if pkg.version:
            line += f" --version {pkg.version}"
        if pkg.source:
            line += f"  # {pkg.source}"
        lines.append(line)
    return "\n".join(lines) + ("\n" if lines else "")


def parse_installed_list(text: str) -> List[WingetPackage]:
    """Parse an installed-apps text list.

    Accepts both list shapes used by the original procedure:

    * ``<id> --version <ver>  # <source>`` (from ``ExportApps.ps1``)
    * ``<id> # <App Name>`` (documented in the folder's README --
      here everything after ``#`` is a comment and is ignored unless
      it names a known source)

    Blank lines and full-line ``#`` comments are skipped. Any token
    other than the package id and a ``--version`` pair is rejected:
    an invalid package id, version, or unexpected token raises
    ``ValueError`` (with the 1-based line number) instead of being
    passed on to winget.
    """
    packages: List[WingetPackage] = []
    for lineno, raw_line in enumerate(text.splitlines(), start=1):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue

        head, sep, comment = line.partition("#")
        tokens = head.split()
        if not tokens:
            continue

        version: Optional[str] = None
        i = 1
        while i < len(tokens):
            token = tokens[i]
            if token == "--version" and i + 1 < len(tokens):
                version = tokens[i + 1]
                i += 2
            elif token.startswith("--version="):
                version = token.split("=", 1)[1]
                i += 1
            else:
                raise ValueError(f"Line {lineno}: unexpected token {token!r}")

        comment_name = comment.strip().lower()
        source = comment_name if sep and comment_name in _KNOWN_SOURCES else None

        try:
            packages.append(
                WingetPackage(package_id=tokens[0], version=version, source=source)
            )
        except ValueError as e:
            raise ValueError(f"Line {lineno}: {e}") from e
    return packages


def load_installed_list(path: Path) -> List[WingetPackage]:
    """Load and parse an installed-apps text list from disk."""
    return parse_installed_list(path.read_text(encoding="utf-8-sig"))


def find_winget() -> Optional[str]:
    """Locate the ``winget`` executable, or return None.

    Checks PATH first (``winget``/``winget.exe``), then the standard
    per-user ``WindowsApps`` alias location used by App Installer.
    """
    found = shutil.which("winget") or shutil.which("winget.exe")
    if found:
        return found
    local_app_data = Path.home() / "AppData" / "Local"
    import os

    env_local = os.environ.get("LOCALAPPDATA")
    if env_local:
        local_app_data = Path(env_local)
    candidate = local_app_data / "Microsoft" / "WindowsApps" / "winget.exe"
    return str(candidate) if candidate.exists() else None


def _default_runner(argv: Sequence[str], timeout: float) -> Any:
    kwargs: dict = {}
    create_no_window = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    if create_no_window:
        kwargs["creationflags"] = create_no_window
    return subprocess.run(  # nosec B603 - fixed argv, no shell
        list(argv),
        capture_output=True,
        text=True,
        timeout=timeout,
        shell=False,
        **kwargs,
    )


@dataclass
class WingetExportResult:
    """Outcome of :meth:`WingetManager.export_apps`."""

    success: bool
    message: str
    output_path: Optional[Path] = None
    text_path: Optional[Path] = None
    packages: List[WingetPackage] = field(default_factory=list)


@dataclass
class WingetImportResult:
    """Outcome of :meth:`WingetManager.import_apps`.

    For a native JSON import winget reports a single exit code for the
    whole batch, so ``succeeded``/``failed`` are all-or-nothing. For a
    text list each package is installed separately and the lists are
    exact.
    """

    success: bool
    message: str
    packages: List[WingetPackage] = field(default_factory=list)
    succeeded: List[WingetPackage] = field(default_factory=list)
    failed: List[Tuple[WingetPackage, str]] = field(default_factory=list)
    log_path: Optional[Path] = None


class WingetManager:
    """Backup/restore installed apps via the ``winget`` CLI.

    Args:
        winget_path: Explicit path to winget.exe. ``None`` (default)
            resolves it via :func:`find_winget`. An empty string forces
            "not available" (used by tests / error handling).
        runner: Subprocess runner with signature
            ``runner(argv, timeout)``; injectable for tests. Defaults
            to ``subprocess.run`` with no shell.
    """

    def __init__(
        self, winget_path: Optional[str] = None, runner: Optional[Runner] = None
    ) -> None:
        self._winget_path = find_winget() if winget_path is None else winget_path
        self._runner: Runner = runner or _default_runner

    @property
    def winget_path(self) -> Optional[str]:
        """Resolved winget executable path, or None if unavailable."""
        return self._winget_path or None

    @property
    def is_available(self) -> bool:
        """True when a winget executable was located."""
        return bool(self._winget_path)

    def _run(self, argv: List[str], timeout: float) -> Tuple[int, str, str]:
        """Run winget and return (returncode, stdout, stderr)."""
        if not self._winget_path:
            return (1, "", "winget not found")
        result = self._runner([self._winget_path, *argv], timeout)
        return (
            int(getattr(result, "returncode", 1)),
            getattr(result, "stdout", "") or "",
            getattr(result, "stderr", "") or "",
        )

    def export_apps(
        self,
        output_path: Path,
        include_versions: bool = False,
        timeout: float = 300,
    ) -> WingetExportResult:
        """Export installed apps to ``output_path`` (winget JSON).

        Also writes ``installed_apps_with_ids.txt`` next to the JSON,
        mirroring ``ExportApps.ps1``. The text file is overwritten on
        every run so stale entries never accumulate.

        Versions are omitted by default: a backup that pins exact
        versions can fail to restore on a newer Windows version once
        Winget withdraws an old installer. Pass
        ``include_versions=True`` only when an exact-version snapshot
        is really wanted.
        """
        if not self.is_available:
            return WingetExportResult(
                success=False,
                message=(
                    "winget was not found. Install 'App Installer' from the "
                    "Microsoft Store and try again."
                ),
            )

        output_path = Path(output_path)
        try:
            output_path.parent.mkdir(parents=True, exist_ok=True)
        except OSError as e:
            return WingetExportResult(
                success=False, message=f"Cannot create export folder: {e}"
            )

        argv = ["export", "-o", str(output_path), "--accept-source-agreements"]
        if include_versions:
            argv.append("--include-versions")

        try:
            returncode, stdout, stderr = self._run(argv, timeout)
        except subprocess.TimeoutExpired:
            return WingetExportResult(
                success=False,
                message=f"winget export timed out after {int(timeout)} seconds.",
                output_path=output_path,
            )
        except OSError as e:
            return WingetExportResult(
                success=False,
                message=f"Failed to run winget export: {e}",
                output_path=output_path,
            )

        if returncode != 0:
            detail = (stderr or stdout).strip()
            return WingetExportResult(
                success=False,
                message=f"winget export failed (exit code {returncode})."
                + (f" {detail}" if detail else ""),
                output_path=output_path,
            )

        if not output_path.exists():
            return WingetExportResult(
                success=False,
                message="Export failed: winget_export.json was not created.",
                output_path=output_path,
            )

        try:
            packages = load_winget_export(output_path)
        except (ValueError, OSError) as e:
            return WingetExportResult(
                success=False,
                message=f"Export file created but could not be parsed: {e}",
                output_path=output_path,
            )

        text_path = output_path.parent / INSTALLED_LIST_FILENAME
        try:
            text_path.write_text(format_installed_list(packages), encoding="utf-8")
        except OSError as e:
            return WingetExportResult(
                success=False,
                message=f"Exported JSON to {output_path} but failed to write "
                f"{INSTALLED_LIST_FILENAME}: {e}",
                output_path=output_path,
                packages=packages,
            )

        return WingetExportResult(
            success=True,
            message=f"Export complete: {len(packages)} packages.",
            output_path=output_path,
            text_path=text_path,
            packages=packages,
        )

    def import_apps(
        self,
        import_path: Path,
        ignore_versions: bool = True,
        timeout: float = 1800,
        progress_callback: Optional[Callable[[int, int, WingetPackage], None]] = None,
        packages: Optional[Sequence[WingetPackage]] = None,
    ) -> WingetImportResult:
        """Restore apps from a winget export JSON or a text list.

        ``.json`` files use native ``winget import`` (one batch).
        ``.txt`` files are installed package-by-package so failures
        can be logged to ``winget_reinstall_log.txt`` beside the list,
        as documented in the original README.

        By default the latest available version of each app is
        installed (``ignore_versions=True``): pinned versions from an
        older backup may no longer be published, or may be
        incompatible with a newer Windows version. Pass
        ``ignore_versions=False`` to honor pinned versions.

        Args:
            packages: Optional subset of the file's packages to
                install (the user's check/uncheck selection). Entries
                are matched against the file by (id, source); only
                matching packages, in file order, are installed. An
                explicitly empty selection is an error, not a silent
                no-op.
        """
        import_path = Path(import_path)
        if not self.is_available:
            return WingetImportResult(
                success=False,
                message=(
                    "winget was not found. Install 'App Installer' from the "
                    "Microsoft Store and try again."
                ),
            )
        if not import_path.exists():
            return WingetImportResult(
                success=False, message=f"Import file not found: {import_path}"
            )
        if packages is not None and len(packages) == 0:
            return WingetImportResult(
                success=False, message="No packages selected to install."
            )

        suffix = import_path.suffix.lower()
        try:
            if suffix == ".json":
                file_packages = load_winget_export(import_path)
                selected = self._select(file_packages, packages)
                if selected is None:
                    return WingetImportResult(
                        success=False,
                        message="None of the selected packages are in that file.",
                        packages=file_packages,
                    )
                return self._import_json(
                    import_path,
                    selected,
                    ignore_versions,
                    timeout,
                    needs_filter=len(selected) < len(file_packages),
                )
            if suffix == ".txt":
                file_packages = load_installed_list(import_path)
                selected = self._select(file_packages, packages)
                if selected is None:
                    return WingetImportResult(
                        success=False,
                        message="None of the selected packages are in that file.",
                        packages=file_packages,
                    )
                return self._import_list(
                    import_path,
                    selected,
                    timeout,
                    progress_callback,
                    ignore_versions,
                )
        except (ValueError, OSError) as e:
            return WingetImportResult(success=False, message=str(e))

        return WingetImportResult(
            success=False,
            message=f"Unsupported import file type '{suffix}'. "
            "Choose a winget export .json or an installed-apps .txt list.",
        )

    @staticmethod
    def _select(
        file_packages: List[WingetPackage],
        packages: Optional[Sequence[WingetPackage]],
    ) -> Optional[List[WingetPackage]]:
        """Intersect a user selection with the file's packages.

        Returns ``file_packages`` unchanged when no selection was
        given, the matching subset in file order when one was, or
        ``None`` when a selection was given but matches nothing.
        """
        if packages is None:
            return file_packages
        wanted = {_package_key(pkg) for pkg in packages}
        selected = [pkg for pkg in file_packages if _package_key(pkg) in wanted]
        return selected or None

    def _import_json(
        self,
        import_path: Path,
        packages: List[WingetPackage],
        ignore_versions: bool,
        timeout: float,
        needs_filter: bool = False,
    ) -> WingetImportResult:
        # A subset selection cannot be expressed to `winget import`,
        # so write a temporary filtered export (original SourceDetails
        # preserved) and import that; the user's file is never modified.
        temp_path: Optional[Path] = None
        effective_path = import_path
        if needs_filter:
            try:
                filtered = build_filtered_export(
                    _load_export_data(import_path),
                    packages,
                    ignore_versions=ignore_versions,
                )
                fd, name = tempfile.mkstemp(prefix="winget_import_", suffix=".json")
                temp_path = Path(name)
                with open(fd, "w", encoding="utf-8") as f:
                    json.dump(filtered, f, indent=2)
                effective_path = temp_path
            except (ValueError, OSError) as e:
                return WingetImportResult(
                    success=False,
                    message=f"Could not prepare selected import: {e}",
                    packages=packages,
                    failed=[(pkg, str(e)) for pkg in packages],
                )

        argv = [
            "import",
            "-i",
            str(effective_path),
            "--accept-package-agreements",
            "--accept-source-agreements",
        ]
        if ignore_versions:
            argv.append("--ignore-versions")

        try:
            try:
                returncode, stdout, stderr = self._run(argv, timeout)
            except subprocess.TimeoutExpired:
                result = WingetImportResult(
                    success=False,
                    message=f"winget import timed out after {int(timeout)} seconds.",
                    packages=packages,
                    failed=[(pkg, "timed out") for pkg in packages],
                )
            except OSError as e:
                result = WingetImportResult(
                    success=False,
                    message=f"Failed to run winget import: {e}",
                    packages=packages,
                    failed=[(pkg, str(e)) for pkg in packages],
                )
            else:
                if returncode == 0:
                    result = WingetImportResult(
                        success=True,
                        message=f"Imported {len(packages)} packages.",
                        packages=packages,
                        succeeded=list(packages),
                    )
                else:
                    detail = (stderr or stdout).strip()
                    message = f"winget import failed (exit code {returncode})."
                    if detail:
                        message += f" {detail}"
                    result = WingetImportResult(
                        success=False,
                        message=message,
                        packages=packages,
                        failed=[
                            (pkg, detail or f"exit code {returncode}")
                            for pkg in packages
                        ],
                    )
            return result
        finally:
            if temp_path is not None:
                temp_path.unlink(missing_ok=True)

    def install_packages(
        self,
        packages: Sequence[WingetPackage],
        timeout_per_package: float = 1800,
        progress_callback: Optional[Callable[[int, int, WingetPackage], None]] = None,
        ignore_versions: bool = False,
    ) -> Tuple[List[WingetPackage], List[Tuple[WingetPackage, str]]]:
        """Install packages one-by-one; return (succeeded, failed).

        Package ids/versions were validated when the WingetPackage
        objects were constructed, and argv is passed without a shell,
        so list contents cannot inject commands. With
        ``ignore_versions`` the pinned ``--version`` is not passed and
        Winget installs the latest available version instead.
        """
        succeeded: List[WingetPackage] = []
        failed: List[Tuple[WingetPackage, str]] = []
        total = len(packages)
        for index, pkg in enumerate(packages, start=1):
            if progress_callback is not None:
                progress_callback(index, total, pkg)
            argv = [
                "install",
                "--id",
                pkg.package_id,
                "--accept-package-agreements",
                "--accept-source-agreements",
            ]
            if pkg.version and not ignore_versions:
                argv += ["--version", pkg.version]
            if pkg.source in _KNOWN_SOURCES:
                argv += ["--source", pkg.source]

            try:
                returncode, stdout, stderr = self._run(argv, timeout_per_package)
            except subprocess.TimeoutExpired:
                failed.append((pkg, f"timed out after {int(timeout_per_package)}s"))
                continue
            except OSError as e:
                failed.append((pkg, str(e)))
                continue

            if returncode == 0:
                succeeded.append(pkg)
            else:
                detail = (stderr or stdout).strip() or f"exit code {returncode}"
                failed.append((pkg, detail))
        return succeeded, failed

    def _import_list(
        self,
        import_path: Path,
        packages: List[WingetPackage],
        timeout: float,
        progress_callback: Optional[Callable[[int, int, WingetPackage], None]],
        ignore_versions: bool = True,
    ) -> WingetImportResult:
        if not packages:
            return WingetImportResult(
                success=False,
                message=f"No packages found in {import_path.name}.",
                packages=packages,
            )

        succeeded, failed = self.install_packages(
            packages,
            timeout_per_package=timeout,
            progress_callback=progress_callback,
            ignore_versions=ignore_versions,
        )

        log_path = self._write_reinstall_log(import_path.parent, failed)
        message = f"Installed {len(succeeded)} of {len(packages)} packages."
        if failed:
            message += f" {len(failed)} failed -- see {log_path.name}."
        return WingetImportResult(
            success=not failed,
            message=message,
            packages=packages,
            succeeded=succeeded,
            failed=failed,
            log_path=log_path,
        )

    @staticmethod
    def _write_reinstall_log(
        directory: Path, failed: List[Tuple[WingetPackage, str]]
    ) -> Path:
        """Write winget_reinstall_log.txt listing failed/skipped apps."""
        log_path = Path(directory) / REINSTALL_LOG_FILENAME
        if failed:
            lines = [
                (
                    f"{pkg.package_id} -- FAILED: {detail.strip().splitlines()[0]}"
                    if detail.strip()
                    else f"{pkg.package_id} -- FAILED"
                )
                for pkg, detail in failed
            ]
            content = "\n".join(lines) + "\n"
        else:
            content = "All packages installed successfully.\n"
        log_path.write_text(content, encoding="utf-8")
        return log_path
