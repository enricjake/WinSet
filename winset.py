#!/usr/bin/env python3
"""
WinSet - Windows Configuration Toolkit
Main entry point for the application
"""

import sys
import os
import tkinter as tk
from tkinter import messagebox
import ctypes
import logging
from logging.handlers import RotatingFileHandler

# Root directory for application data in the user's LOCALAPPDATA folder.
# Used to store logs and other persistent data for the WinSet application.
_app_data_root = os.getenv("LOCALAPPDATA", os.path.expanduser("~"))

# Path to the WinSet log directory inside LOCALAPPDATA.
# All application logs are stored here.
_log_dir = os.path.join(_app_data_root, "WinSet")

# Create the log directory if it does not already exist.
os.makedirs(_log_dir, exist_ok=True)

# Configure the Python logging system with two handlers:
#   1. RotatingFileHandler: writes logs to a file, rotating after 1 MB with up to 3 backups.
#   2. StreamHandler: also prints log messages to the console (stdout).
logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s - %(name)s - %(levelname)s - %(message)s",
    handlers=[
        RotatingFileHandler(
            filename=os.path.join(_log_dir, "winset.log"),
            maxBytes=1024 * 1024,  # 1 MB max file size before rotation
            backupCount=3,  # Keep up to 3 rotated backup log files
        ),
        logging.StreamHandler(),  # Also log to console for developer visibility
    ],
)

# Application logger for this module, used throughout winset.py for diagnostic messages.
logger = logging.getLogger(__name__)

# Add the 'src' directory to Python's module search path so that
# application modules (e.g. src.gui.main_window) can be imported directly.
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "src"))


def check_admin():
    """Check if the current process is running with administrator privileges on Windows.

    Returns:
        bool: True if the process has admin rights, False otherwise.
    """
    try:
        # IsElevated() is more reliable than IsUserAnAdmin() on modern Windows.
        return ctypes.windll.shell32.IsElevated() != 0
    except (OSError, AttributeError):
        # Fallback for older Windows or non-Windows environments
        try:
            return ctypes.windll.shell32.IsUserAnAdmin() != 0
        except Exception:
            return False


def is_frozen():
    """Check if the application is running as a frozen PyInstaller executable.

    Returns:
        bool: True if running as .exe, False if running as script.
    """
    return getattr(sys, "frozen", False) and hasattr(sys, "_MEIPASS")


def get_executable_path():
    """Get the path to the current executable.

    For frozen PyInstaller apps, returns the bundled .exe path.
    For script execution, returns sys.executable.

    Returns:
        str: Path to the executable.
    """
    if is_frozen():
        # PyInstaller temp extraction folder - use sys.executable for the actual .exe
        return sys.executable
    return sys.executable


# Sentinel argument appended when relaunching elevated, so the new
# process can tell "already tried to elevate" from a fresh start and
# refuse to loop UAC prompts forever if it is somehow still not admin.
ELEVATED_SENTINEL = "--winset-elevated"


def relaunch_as_admin():
    """Relaunch this process elevated via ShellExecute 'runas'.

    Returns the ShellExecuteW result: a value > 32 means success,
    <= 32 is a ShellExecute error code (e.g. 5 = user declined the
    Windows UAC consent prompt, which always applies).
    """
    exe_path = get_executable_path()
    params = " ".join([*sys.argv, ELEVATED_SENTINEL])
    return ctypes.windll.shell32.ShellExecuteW(None, "runas", exe_path, params, None, 1)


def main():
    """Main entry point for the WinSet application.

    Performs the following steps:
    1. Creates the root Tkinter window (hidden initially).
    2. Checks for administrator privileges; if not elevated, relaunches
       itself as administrator automatically (no in-app confirmation;
       the Windows UAC consent prompt itself still applies).
    3. Imports and initializes the MainWindow GUI.
    4. Starts the Tkinter event loop.
    """
    logger.info("Starting WinSet application")

    # Create the root Tkinter window but keep it hidden until the GUI is fully initialized.
    root = tk.Tk()
    root.withdraw()

    # WinSet always runs elevated: modifying Windows Registry and system
    # settings requires administrator privileges. Relaunch automatically
    # instead of asking the user to confirm in-app first.
    if not check_admin():
        if ELEVATED_SENTINEL in sys.argv:
            # Already relaunched once and still not elevated — do not
            # loop UAC prompts; tell the user and stop.
            logger.error("Relaunched elevated but still not administrator; giving up")
            messagebox.showerror(
                "Administrator Rights Required",
                "WinSet could not restart as administrator.\n\n"
                "Please run WinSet.exe as administrator manually "
                "(right-click → Run as administrator).",
            )
            root.destroy()
            sys.exit(1)

        logger.warning(
            "Not running as administrator; relaunching elevated automatically"
        )
        result = relaunch_as_admin()
        if result <= 32:
            logger.error(f"Elevation relaunch failed (ShellExecuteW error {result})")
            messagebox.showerror(
                "Administrator Rights Required",
                "WinSet could not restart as administrator "
                f"(error {result}).\n\n"
                "Please run WinSet.exe as administrator manually "
                "(right-click → Run as administrator).",
            )
            root.destroy()
            sys.exit(1)

        logger.info("Relaunching as administrator")
        # Close the hidden root window and exit; the elevated copy takes over.
        root.destroy()
        sys.exit(0)

    logger.info("Running with administrator privileges")

    # Import MainWindow here (lazy import) to avoid circular import issues,
    # since src.gui.main_window imports from other src modules.
    from src.gui.main_window import MainWindow

    # Initialize the main application window, passing the existing root Tk instance.
    app = MainWindow(root)

    # Reveal the window now that the GUI is fully set up.
    root.deiconify()

    # Set the application icon AFTER window is visible
    try:
        from ctypes import wintypes

        # Load the icon
        hicon = None

        if is_frozen():
            # When frozen, load icon from the exe
            exe_path = sys.executable
            try:
                # Use ExtractIcon to get icon from exe
                hicon = ctypes.windll.shell32.ExtractIconW(0, exe_path, 0)
            except Exception:
                pass
        else:
            # When running from source, use the icon.ico file
            icon_path = os.path.join(os.path.dirname(__file__), "docs", "icon.ico")
            if os.path.exists(icon_path):
                # LoadImage to load the icon from file
                LR_LOADFROMFILE = 0x0010
                IMAGE_ICON = 1
                hicon = ctypes.windll.user32.LoadImageW(
                    0, icon_path, IMAGE_ICON, 0, 0, LR_LOADFROMFILE
                )

        # Set icon using Windows API for proper taskbar icon
        if hicon and hicon != 0:
            # Get window handle and set icon
            hwnd = ctypes.windll.user32.GetParent(root.winfo_id())
            WM_SETICON = 0x0080
            ICON_SMALL = 0
            ICON_BIG = 1

            ctypes.windll.user32.SendMessageW(hwnd, WM_SETICON, ICON_SMALL, hicon)
            ctypes.windll.user32.SendMessageW(hwnd, WM_SETICON, ICON_BIG, hicon)

        # Force update
        root.update_idletasks()

    except Exception as e:
        logger.warning(f"Failed to set icon: {e}")
        # Fallback to tkinter's iconbitmap
        try:
            icon_path = os.path.join(os.path.dirname(__file__), "docs", "icon.ico")
            if os.path.exists(icon_path):
                root.iconbitmap(icon_path)
        except Exception:
            pass

    # Start the Tkinter event loop — blocks until the window is closed.
    root.mainloop()

    logger.info("Application closed")


if __name__ == "__main__":
    # Entry point when running this script directly (not imported as a module).
    main()
