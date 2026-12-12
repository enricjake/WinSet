"""
Build script for WinSet — packages the app into a standalone Windows .exe
using PyInstaller.

Usage:
    python scripts/build_exe.py                     # build (Windows only)
    python scripts/build_exe.py --bump patch        # bump version, then build
    python scripts/build_exe.py --bump-only patch   # bump src/version.py and exit
    python scripts/build_exe.py --set-version 0.0.7-alpha
    python scripts/build_exe.py --compute-next-version v0.0.6-alpha ...

Version auto-increment: ``--bump`` increments the requested component
of VERSION in src/version.py (patch by +0.0.1) before building. CI
instead derives the next release version from the latest existing
release tag via ``--compute-next-version`` and writes it back with
``--set-version``, so consecutive releases never reuse a tag.
"""

import argparse
import re
import subprocess  # For spawning the PyInstaller process as a child process
import sys  # For sys.executable (the current Python interpreter path) and sys.exit (clean exit with status codes)
import shutil  # For shutil.rmtree — recursively deletes directories (used to clean build artefacts)
import os  # For os.pathsep — the platform-specific path separator (';' on Windows, ':' on Unix)
from pathlib import (
    Path,
)  # For Path-based filesystem operations (resolve, exists, parent, / operator)
import importlib.util  # For importlib.util.find_spec — checks whether a module is installed without importing it

# Absolute path to the root of the WinSet repository.
# __file__ is the path of this script (scripts/build_exe.py).
# .resolve() normalises it to an absolute path with symlinks resolved.
# .parent gives the 'scripts' directory; .parent.parent gives the project root.
# All other paths in this file are derived from PROJECT_ROOT.
PROJECT_ROOT = Path(__file__).resolve().parent.parent
VERSION_FILE = PROJECT_ROOT / "src" / "version.py"

_VERSION_RE = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)(-.+)?$")
_VERSION_LINE_RE = re.compile(r'VERSION\s*=\s*"([^"]+)"')


def parse_version(version):
    """Parse 'vX.Y.Z[-suffix]' into ((major, minor, patch), suffix).

    Raises ValueError for anything that is not X.Y.Z with an optional
    leading ``v`` and optional ``-suffix`` (e.g. ``-alpha``).
    """
    match = _VERSION_RE.match(str(version).strip())
    if not match:
        raise ValueError(f"Invalid version: {version!r} (expected X.Y.Z[-suffix])")
    numbers = tuple(int(match.group(i)) for i in (1, 2, 3))
    return numbers, match.group(4) or ""


def format_version(numbers, suffix=""):
    """Render ((major, minor, patch), suffix) back to a version string."""
    major, minor, patch = numbers
    return f"{major}.{minor}.{patch}{suffix}"


def bump_version(version, part="patch"):
    """Increment one component of a version, preserving any suffix.

    patch: 0.0.6-alpha -> 0.0.7-alpha
    minor: 0.0.6-alpha -> 0.1.0-alpha   (patch resets to 0)
    major: 0.0.6-alpha -> 1.0.0-alpha   (minor and patch reset to 0)
    """
    (major, minor, patch), suffix = parse_version(version)
    if part == "patch":
        patch += 1
    elif part == "minor":
        minor += 1
        patch = 0
    elif part == "major":
        major += 1
        minor = 0
        patch = 0
    else:
        raise ValueError(f"Invalid bump part: {part!r}")
    return format_version((major, minor, patch), suffix)


def latest_version(tags):
    """Return the highest semver in an iterable of tag names, or None.

    Non-semver tags are ignored; a leading ``v`` is optional.
    """
    best = None
    for tag in tags or []:
        try:
            numbers, suffix = parse_version(tag)
        except ValueError:
            continue
        candidate = format_version(numbers, suffix)
        if best is None or numbers > parse_version(best)[0]:
            best = candidate
    return best


def next_release_version(current_version, tags):
    """Compute the next release version from the file version + tags.

    This is what makes consecutive CI releases auto-increment by
    +0.0.1 (patch) instead of overwriting the previous release:

    * No usable tags      -> the current file version, unchanged.
    * File ahead of tags  -> the file version (someone bumped it
      manually ahead of the latest release), unchanged.
    * Tags at/astride file -> latest tag bumped by one patch
      (suffix preserved, e.g. v0.0.6-alpha -> 0.0.7-alpha).
    """
    current_numbers, current_suffix = parse_version(current_version)
    latest = latest_version(tags)
    if latest is None:
        return format_version(current_numbers, current_suffix)
    latest_numbers, latest_suffix = parse_version(latest)
    if latest_numbers < current_numbers:
        return format_version(current_numbers, current_suffix)
    return bump_version(latest, "patch")


def read_current_version(version_file=None):
    """Read the VERSION string from src/version.py (or a given file)."""
    path = Path(version_file) if version_file else VERSION_FILE
    match = _VERSION_LINE_RE.search(path.read_text(encoding="utf-8"))
    if not match:
        raise ValueError(f'No VERSION = "..." line found in {path}')
    return match.group(1)


def write_version(new_version, version_file=None):
    """Write ``new_version`` into src/version.py, validating its format.

    Also keeps the MAJOR/MINOR/PATCH annotation comments in sync.
    Returns the validated version string (without any leading ``v``).
    """
    numbers, suffix = parse_version(new_version)
    clean = format_version(numbers, suffix)
    path = Path(version_file) if version_file else VERSION_FILE
    text = path.read_text(encoding="utf-8")
    text, count = _VERSION_LINE_RE.subn(f'VERSION = "{clean}"', text)
    if count != 1:
        raise ValueError(f"Expected exactly one VERSION line in {path}, found {count}")
    for label, value in zip(("MAJOR", "MINOR", "PATCH"), numbers):
        text = re.sub(rf"({label} )\(\d+\)", rf"\g<1>({value})", text, count=1)
    path.write_text(text, encoding="utf-8")
    return clean


def bump_version_file(part="patch", version_file=None):
    """Bump VERSION in src/version.py by one component; return it."""
    current = read_current_version(version_file)
    return write_version(bump_version(current, part), version_file)


def expected_executable_name(platform_name=None):
    """Return the PyInstaller output filename for the given platform.

    PyInstaller cannot cross-compile: it only ever builds executables
    for the host operating system. On Windows that is ``WinSet.exe``;
    anywhere else the output is a same-OS binary (e.g. a Linux ELF
    named ``WinSet``) that will not run on Windows.
    """
    platform_name = sys.platform if platform_name is None else platform_name
    return "WinSet.exe" if platform_name == "win32" else "WinSet"


def check_build_platform(platform_name=None):
    """Explain why a Windows .exe cannot be built on this platform.

    Returns an error message string when the host is not Windows, or
    None when building here will produce a real Windows executable.
    """
    platform_name = sys.platform if platform_name is None else platform_name
    if platform_name == "win32":
        return None
    return (
        f"Error: WinSet.exe can only be built on Windows "
        f"(this machine is '{platform_name}').\n"
        "PyInstaller does not cross-compile — it packages for the host "
        "OS, so building here would produce a Linux/macOS binary that "
        "Windows cannot run (and WinSet needs Windows-only modules "
        "such as winreg/pywin32).\n\n"
        "Build it one of these ways instead:\n"
        "  1. On a Windows machine:  python scripts/build_exe.py\n"
        "  2. Via GitHub Actions: push to main, or run the "
        '"CI & Release" workflow manually (workflow_dispatch) —\n'
        "     it builds on windows-latest and attaches dist/WinSet.exe "
        "to a draft release."
    )


def clean_dist():
    """Remove previous build artefacts."""
    # Iterate over the two directories PyInstaller creates during a build:
    #   "dist"  — contains the final compiled executable(s)
    #   "build" — contains intermediate build files (work files, .spec cache, etc.)
    for folder in ("dist", "build"):
        # Construct the full path by joining the folder name onto PROJECT_ROOT.
        # The '/' operator on a Path object performs OS-aware path joining.
        path = PROJECT_ROOT / folder

        # Only attempt deletion if the folder actually exists from a prior build.
        if path.exists():
            try:
                # shutil.rmtree removes the directory tree recursively,
                # deleting all files and subdirectories within it.
                shutil.rmtree(path)
                print(f"Cleaned {folder}/")
            except PermissionError:
                # On Windows, a PermissionError occurs if the exe is still running
                # (the OS locks the file). Prompt the user to close it first.
                print(f"Error: Access denied while cleaning '{folder}'.")
                print("Please ensure 'WinSet.exe' is closed and try again.")
                # Exit with code 1 to signal failure to any calling script or CI pipeline.
                sys.exit(1)


def build():
    """Run PyInstaller to produce a single-file executable."""

    # --- Pre-flight check ---
    # Verify PyInstaller is installed before attempting to run it.
    # find_spec returns None if the module is not on sys.path, avoiding a
    # costly import and any side effects it might trigger.
    if importlib.util.find_spec("PyInstaller") is None:
        print("Error: PyInstaller module not found.")
        print("Please run: pip install pyinstaller")
        sys.exit(1)

    # --- Path definitions for PyInstaller inputs ---
    # main_script: the application's entry-point Python file.
    # PyInstaller analyses this file to discover all transitive imports.
    main_script = PROJECT_ROOT / "winset.py"

    # icon_path: the .ico file used as the Windows application icon for the exe.
    # Located under the docs/ directory in the repository.
    icon_path = PROJECT_ROOT / "docs" / "icon.ico"

    # presets_data_path: tells PyInstaller to bundle the 'presets' directory
    # into the frozen application. The format is "source;dest" on Windows or
    # "source:dest" on Unix. os.pathsep provides the correct separator for
    # the current platform.
    presets_data_path = f"{PROJECT_ROOT / 'presets'}{os.pathsep}presets"

    # resources_data_path: tells PyInstaller to bundle the 'src/resources'
    # directory (which contains settings/config resources for WinSet).
    # The destination inside the bundle is "src/resources".
    resources_data_path = (
        f"{PROJECT_ROOT / 'src' / 'resources'}{os.pathsep}src/resources"
    )

    # --- Assemble the PyInstaller command-line arguments ---
    # cmd is a list of strings that will be passed to subprocess.Popen.
    # Each element corresponds to one shell token (no shell=True needed).
    cmd = [
        sys.executable,  # The current Python interpreter (ensures we use the same env)
        "-m",
        "PyInstaller",  # Invoke PyInstaller as a module so we don't depend on PATH
        "--onefile",  # Produce a single self-extracting .exe instead of a folder of files
        "--windowed",  # Mark the exe as a GUI application (no console window pops up).
        # On Windows this sets the subsystem to IMAGE_SUBSYSTEM_WINDOWS_GUI.
        "--name",
        "WinSet",  # Base name for the output exe and the .spec file (WinSet.exe)
        "--icon",
        str(icon_path) if icon_path.exists() else "NONE",
        # Embed the icon in the exe. Falls back to "NONE" (no icon)
        # if the .ico file is missing, so the build doesn't fail.
        "--add-data",
        presets_data_path,
        # Include the presets folder as bundled data.
        # At runtime, PyInstaller extracts it to a temp dir accessible
        # via sys._MEIPASS / sys.executable path tricks.
        "--add-data",
        resources_data_path,
        # Include the settings resources folder as bundled data.
        str(main_script),  # The script PyInstaller should analyse and freeze.
    ]

    print("Running PyInstaller…")

    # --- Execute PyInstaller as a subprocess ---
    # cwd=PROJECT_ROOT ensures PyInstaller creates its 'dist' and 'build'
    # directories at the project root, keeping the output predictable.
    # We use Popen (not run) so we can handle KeyboardInterrupt cleanly.
    try:
        process = subprocess.Popen(cmd, cwd=PROJECT_ROOT)
        # .communicate() reads stdout/stderr and waits for the process to finish.
        # Passing no timeout means we wait indefinitely — PyInstaller builds
        # can take several minutes for large projects.
        stdout, stderr = process.communicate()
    except KeyboardInterrupt:
        # If the user presses Ctrl+C while PyInstaller is running, we need to
        # terminate the child process gracefully so it doesn't leave zombie
        # processes or locked files behind.
        print("\nBuild interrupted. Terminating PyInstaller…")
        process.terminate()  # Send SIGTERM (or TerminateProcess on Windows)
        try:
            # Give the process up to 5 seconds to exit gracefully.
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            # If it still hasn't exited, force-kill it immediately.
            process.kill()
            process.wait()  # Reap the process to avoid a zombie
        print("Build cancelled.")
        sys.exit(1)

    # --- Check the exit code ---
    # A non-zero return code means PyInstaller encountered an error
    # (e.g. missing dependency, import analysis failure).
    if process.returncode != 0:
        print("Build failed.")
        # Propagate PyInstaller's exit code so CI systems can detect the failure.
        sys.exit(process.returncode)

    # Build succeeded — verify the expected artifact actually exists
    # before claiming success. (Printed unconditionally in the past,
    # which reported a WinSet.exe even for a Linux ELF build.)
    # dist/WinSet.exe is the single-file bundle users can distribute.
    output_path = PROJECT_ROOT / "dist" / expected_executable_name()
    if not output_path.exists():
        dist_dir = PROJECT_ROOT / "dist"
        found = (
            ", ".join(p.name for p in sorted(dist_dir.iterdir()))
            if dist_dir.exists()
            else "(dist/ does not exist)"
        )
        print(f"Error: PyInstaller exited 0 but {output_path} was not created.")
        print(f"Contents of dist/: {found}")
        sys.exit(1)
    print(f"Build complete — output is in {output_path}")


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description="Build WinSet.exe with PyInstaller.")
    parser.add_argument(
        "--bump",
        choices=("patch", "minor", "major"),
        help="Increment VERSION in src/version.py before building (+0.0.1 for patch).",
    )
    parser.add_argument(
        "--bump-only",
        choices=("patch", "minor", "major"),
        metavar="PART",
        help="Bump VERSION and exit without building (works on any OS).",
    )
    parser.add_argument(
        "--set-version",
        metavar="VERSION",
        help="Write VERSION (X.Y.Z[-suffix]) into src/version.py and exit.",
    )
    parser.add_argument(
        "--compute-next-version",
        nargs="*",
        metavar="TAG",
        help="Print the next auto-incremented release version given "
        "existing release tags, and exit (used by CI).",
    )
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)

    # Version-only modes first: they must work on any OS (CI computes
    # the next tag before the Windows build; developers may bump from
    # a non-Windows checkout).
    if args.compute_next_version is not None:
        print(next_release_version(read_current_version(), args.compute_next_version))
        return 0
    if args.set_version:
        print(write_version(args.set_version))
        return 0
    if args.bump_only:
        print(bump_version_file(args.bump_only))
        return 0

    # Fail fast on non-Windows hosts, before wiping dist/ or bumping:
    # a build here could only ever produce a non-.exe host binary.
    platform_error = check_build_platform()
    if platform_error:
        print(platform_error)
        sys.exit(1)

    if args.bump:
        print(f"Bumped version to {bump_version_file(args.bump)}")

    clean_dist()  # Wipe out any previous build outputs
    build()  # Run PyInstaller to create the new exe
    return 0


# Entry point: executed only when this script is run directly,
# not when it is imported as a module by another script.
if __name__ == "__main__":
    sys.exit(main())
