"""
Apps package for WinSet
=======================

Backup and restore of installed applications via the Windows Package
Manager (`winget`) command-line tool.

This package intentionally does not import any Windows-only modules
(no ``winreg``, no PowerShell handler) so the Winget export/import
parsing logic can be unit-tested on any platform.  The actual
``winget`` subprocess is only spawned when the operations below are
invoked on a Windows machine where ``winget`` is available.

Exports:
    WingetManager -- Runs ``winget export`` / ``winget import`` and
        per-package ``winget install``.
    WingetPackage -- One package (identifier, pinned version, source).
    parse_winget_export, parse_installed_list, format_installed_list
"""
