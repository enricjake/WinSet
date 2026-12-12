"""
Main window for WinSet application - Professional Configuration Tool Design.

This module implements the primary graphical user interface for WinSet, providing:
- A tabbed interface (Home, Presets, Manual Configuration, Apps (Winget), History)
- Expandable setting rows with sliders, buttons, and text entry controls
- Preset creation and application wizards
- Settings import/export functionality
- System restore point integration
- Direct links to Windows Settings pages

The UI uses a dark-mode Fluent Design-inspired theme with the Tkinter 'clam' style.
"""

import subprocess  # Used to launch system tools (control.exe, ms-settings URIs, etc.)
import tkinter as tk  # Core GUI toolkit
from tkinter import ttk, messagebox, filedialog  # Themed widgets, dialogs, file pickers
import sys  # System-level operations (e.g., sys.executable for restart)
import os  # Filesystem path operations
from pathlib import Path  # Path objects for winget export/import files
import copy  # Deep-copy for preset configuration objects
import threading  # Background task execution to keep UI responsive
import time  # Time-related utilities (currently unused but reserved)
import re  # Regular expressions
import binascii  # Binary-to-ASCII conversions
import struct  # C-style structure packing/unpacking
from typing import (
    Optional,
    Dict,
    Any,
    List,
)  # Type hints for class attributes and methods

# ── Manager / backend imports ────────────────────────────────────────────────
# Each manager handles a specific domain of WinSet functionality.
from src.storage.exporter import ProfileExporter  # Serialize settings to JSON files
from src.storage.importer import ProfileImporter  # Load settings from JSON files
from src.presets.preset_manager import (
    PresetManager,
)  # Load/apply built-in & custom presets
from src.utils.backup_manager import BackupManager  # System restore point creation
from src.core.registry_handler import (
    RegistryHandler,
)  # Read/write Windows Registry values
from src.core.powershell_handler import (
    PowerShellHandler,
)  # Execute PowerShell commands safely
from src.core.setting_loader import (
    SettingLoader,
)  # Parse settings.json into model objects
from src.core.history_manager import HistoryManager  # Log changes to SQLite database
from src.apps.winget_manager import (  # Backup/restore installed apps via winget
    WingetManager,
    load_installed_list,
    load_winget_export,
)
from src.gui.theme import (  # Light/dark palettes + preference persistence
    THEMES,
    load_theme_preference,
    resolve_theme,
    save_theme_preference,
)
from src.models.setting import (
    RegistrySetting,
    SettingCategory,
    SettingType,
    Setting,
)  # Data models


class MainWindow:
    """Main application window with professional configuration tool design.

    Orchestrates all UI tabs (Home, Presets, Manual, History) and delegates
    system operations to the various manager/handler backend classes.

    Attributes:
        root: The root Tkinter window instance.
        bg_color / fg_color / self.accent_color / border_color:
            Dark-mode colour palette used throughout the UI.
        notebook: The ttk.Notebook that hosts the four main tabs.
        *_frame: Individual tab frames (home, presets, manual, history).
        *_canvas / *_scrollable / *_window_id:
            Canvas-based scrolling infrastructure for each tab.
        manual_vars: Maps setting IDs to their Tkinter control variables.
        expanded_setting_id: Tracks which setting row is currently expanded.
        is_busy: Flag preventing concurrent background operations.
        restart_pending: Set True when a change requires a system restart.
        preset_manager / importer / exporter / backup_manager /
        registry_handler / powershell_handler / setting_loader /
        history_manager: Backend managers for each domain.
    """

    def __init__(self, root: tk.Tk):
        """Initialize the MainWindow, build the UI, and centre it on screen.

        Args:
            root: The root Tk instance created by winset.py main().
        """
        from src.version import VERSION  # Lazy import to avoid circular deps

        self._app_version = VERSION
        self.root = root
        self.root.title(f"WinSet - v{VERSION} - Windows Configuration Toolkit")

        # ── Theme colours (set properly in _setup_ui via _set_palette) ───
        self.bg_color: str = ""
        self.fg_color: str = ""
        self.accent_color: str = ""
        self.border_color: str = ""
        self.theme_name: str = "dark"
        self._ttk_style = None
        self._themed_bg_widgets: list = []
        self.theme_toggle_button = None

        # ── Widget references (created in _setup_ui / tab builders) ──────
        self.main_frame: ttk.Frame
        self.notebook: ttk.Notebook
        self.home_frame: ttk.Frame
        self.presets_frame: ttk.Frame
        self.manual_frame: ttk.Frame
        self.status_frame: Optional[ttk.Frame] = None
        self.status_label: Optional[ttk.Label] = None
        self.progress_bar: Optional[ttk.Progressbar] = None
        self.search_var: tk.StringVar

        # Manual Configuration tab scrolling infrastructure
        self.manual_canvas: tk.Canvas
        self.manual_scrollable: tk.Frame
        self.manual_window_id: int
        self.manual_vars: Dict[str, Any] = {}
        self.expanded_setting_id: Optional[str] = None

        # Home tab scrolling infrastructure
        self.home_canvas: tk.Canvas
        self.home_scrollable: tk.Frame
        self.home_window_id: int

        # Presets tab scrolling infrastructure
        self.presets_canvas: tk.Canvas
        self.presets_scrollable: tk.Frame
        self.presets_window_id: int

        # ── Application state flags ──────────────────────────────────────
        self.is_busy: bool = False
        self.restart_pending: bool = False

        # ── Window geometry ──────────────────────────────────────────────
        self.root.geometry("1100x750")
        self.root.minsize(1000, 700)

        # ── Backend managers (one per domain) ────────────────────────────
        self.preset_manager = PresetManager()
        self.importer = ProfileImporter()
        self.exporter = ProfileExporter()
        self.backup_manager = BackupManager()
        self.registry_handler = RegistryHandler()
        self.powershell_handler = PowerShellHandler()
        self.setting_loader = SettingLoader()
        self.history_manager = HistoryManager()
        self.winget_manager = WingetManager()
        # Winget version policy: versions are NOT pinned by default.
        # An exact version from an older backup may no longer be
        # published, or may be incompatible with a newer Windows
        # version, so both export (pinning) and import (using a pinned
        # version) are opt-in. The import selection dialog owns the
        # pinned-version choice; it defaults to installing the latest.
        self.winget_include_versions_var = tk.BooleanVar(value=False)
        self.registry_cache: Dict[tuple, Any] = {}  # Cache for registry values to prevent UI lag

        # ── Category checkbox state (used in export/import dialogs) ──────
        self.category_vars: Dict[str, tk.BooleanVar] = {}
        for category in self.setting_loader.get_categories():
            self.category_vars[category.name] = tk.BooleanVar(value=True)

        # Build the full UI and centre the window on screen
        self._setup_ui()
        self.center_window()

    def center_window(self):
        """Centre the main window on the primary monitor.

        Forces Tk to process pending geometry changes first (update_idletasks)
        so that winfo_width/height return the actual rendered size, then
        calculates the x/y offset to centre the window on screen.
        """
        self.root.update_idletasks()
        width = self.root.winfo_width()
        height = self.root.winfo_height()
        x = (self.root.winfo_screenwidth() // 2) - (width // 2)
        y = (self.root.winfo_screenheight() // 2) - (height // 2)
        self.root.geometry(f"{width}x{height}+{x}+{y}")

    def select_all_categories(self):
        """Check every category checkbox (used by export/import dialogs)."""
        for var in self.category_vars.values():
            var.set(True)

    def clear_all_categories(self):
        """Uncheck every category checkbox (used by export/import dialogs)."""
        for var in self.category_vars.values():
            var.set(False)

    # ── Theme (light/dark) ─────────────────────────────────────────────────
    # Palettes live in src/gui/theme.py (Fluent-inspired layered surfaces:
    # neutral canvas + surface cards + one accent). The initial theme is
    # the saved preference, else the Windows app theme, else dark.

    def _theme_settings_path(self):
        """Path of the JSON file holding the user's theme preference."""
        base = os.getenv("LOCALAPPDATA") or str(Path.home())
        return Path(base) / "WinSet" / "ui_settings.json"

    def _initial_theme_name(self):
        """Resolve the startup theme: saved pref > Windows setting > dark."""
        saved = load_theme_preference(self._theme_settings_path())
        system_light = None
        try:
            system_light = self.registry_handler.read_value(
                "HKEY_CURRENT_USER",
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "AppsUseLightTheme",
            )
        except Exception:
            system_light = None
        return resolve_theme(saved, system_light)

    def _set_palette(self, theme_name):
        """Load a palette from THEMES into self.*_color attributes."""
        palette = THEMES[theme_name]
        self.theme_name = theme_name
        for key, value in palette.items():
            setattr(self, f"{key}_color", value)

    def _register_bg_widget(self, widget):
        """Track a tk widget whose background follows the theme canvas."""
        if widget not in self._themed_bg_widgets:
            self._themed_bg_widgets.append(widget)

    def _update_theme_toggle_button(self):
        """Label the header toggle with the mode it switches to."""
        if not getattr(self, "theme_toggle_button", None):
            return
        try:
            self.theme_toggle_button.configure(
                text="☀️ Light mode" if self.theme_name == "dark" else "🌙 Dark mode"
            )
        except Exception:
            pass

    def _toggle_theme(self):
        """Switch between light and dark mode."""
        self._apply_theme("light" if self.theme_name == "dark" else "dark")

    def _apply_theme(self, theme_name):
        """Apply a theme live: restyle ttk, repaint canvases, rebuild tabs.

        Static ttk widgets follow the styles automatically. Widgets
        with explicit tk backgrounds are repainted via the registry of
        themed widgets, preset cards/manual rows are rebuilt (search
        text and expansion state are preserved), and the history
        treeview is restyled and refreshed.
        """
        self._set_palette(theme_name)
        save_theme_preference(self._theme_settings_path(), theme_name)
        if self._ttk_style is not None:
            self._configure_styles(self._ttk_style)
        self.root.configure(bg=self.bg_color)
        for widget in list(self._themed_bg_widgets):
            try:
                if widget.winfo_exists():
                    widget.configure(bg=self.bg_color)
            except Exception:
                pass
        self._update_theme_toggle_button()
        if hasattr(self, "history_tree"):
            self._configure_history_tree_style()
            self._refresh_history_tab()
        if hasattr(self, "presets_frame"):
            self._refresh_presets_tab()
        if hasattr(self, "manual_scrollable"):
            self.refresh_manual_config()

    def _configure_history_tree_style(self):
        """(Re)apply palette colours to the History treeview and its tags."""
        style = ttk.Style()
        style.configure(
            "Treeview",
            background=self.surface_color,
            foreground=self.fg_color,
            fieldbackground=self.surface_color,
            rowheight=35,
            borderwidth=0,
            font=("Segoe UI", 10),
        )
        style.configure(
            "Treeview.Heading",
            background=self.surface_alt_color,
            foreground=self.fg_color,
            font=("Segoe UI", 10, "bold"),
            borderwidth=1,
        )
        style.map(
            "Treeview",
            background=[("selected", self.accent_color)],
            foreground=[("selected", self.accent_fg_color)],
        )
        if hasattr(self, "history_tree"):
            self.history_tree.tag_configure("oddrow", background=self.surface_alt_color)
            self.history_tree.tag_configure("evenrow", background=self.surface_color)

    def _configure_styles(self, style):
        """Configure all ttk styles from the current palette.

        Called once during setup and again on every theme switch.
        """
        # Frames & labels
        style.configure("TFrame", background=self.bg_color)
        style.configure(
            "TLabel", background=self.bg_color, foreground=self.fg_color, font=("Segoe UI", 10)
        )
        style.configure(
            "Header.TLabel",
            background=self.bg_color,
            font=("Segoe UI", 20, "bold"),
            foreground=self.accent_color,
        )
        style.configure(
            "Bold.TLabel",
            background=self.bg_color,
            font=("Segoe UI", 11, "bold"),
            foreground=self.fg_color,
        )
        style.configure(
            "Setting.TLabel",
            background=self.bg_color,
            font=("Segoe UI", 11, "bold"),
            foreground=self.fg_color,
        )
        style.configure(
            "Description.TLabel",
            background=self.bg_color,
            font=("Segoe UI", 10),
            foreground=self.muted_color,
        )

        style.configure(
            "TButton",
            background=self.button_bg_color,
            foreground=self.fg_color,
            font=("Segoe UI", 10),
            padding=8,
            borderwidth=0,
            relief="flat",
        )
        style.map(
            "TButton",
            background=[("active", self.button_active_color), ("pressed", self.accent_color)],
            foreground=[("pressed", self.pressed_fg_color)],
        )

        style.configure(
            "Accent.TButton",
            background=self.accent_color,
            foreground=self.accent_fg_color,
            font=("Segoe UI", 10, "bold"),
            padding=8,
            borderwidth=0,
            relief="flat",
        )
        style.map(
            "Accent.TButton", background=[
                ("active", self.accent_active_color),
                ("pressed", self.accent_pressed_color),
            ]
        )

        style.configure(
            "TCheckbutton",
            background=self.bg_color,
            foreground=self.fg_color,
            font=("Segoe UI", 10),
        )

        style.configure(
            "TEntry",
            fieldbackground=self.field_bg_color,
            foreground=self.fg_color,
            insertcolor=self.fg_color,
            borderwidth=1,
            relief="solid",
            font=("Segoe UI", 10),
        )

        style.configure(
            "TLabelframe",
            background=self.bg_color,
            borderwidth=1,
            relief="solid",
        )
        style.configure(
            "TLabelframe.Label",
            background=self.bg_color,
            foreground=self.accent_color,
            font=("Segoe UI", 10, "bold"),
        )

        style.configure("TNotebook", background=self.bg_color, borderwidth=0)
        style.configure(
            "TNotebook.Tab",
            background=self.tab_bg_color,
            foreground=self.fg_color,
            padding=[24, 12],
            font=("Segoe UI", 10, "normal"),
            borderwidth=0,
            relief="flat",
            focuscolor="none",
        )
        # Windows 11 style mapping with consistent padding to prevent shrinking
        style.map(
            "TNotebook.Tab",
            background=[("selected", self.tab_selected_color), ("active", self.tab_active_color)],
            foreground=[("selected", self.accent_color), ("active", self.fg_color)],
            padding=[("selected", [24, 12]), ("active", [24, 12])],
        )

        style.configure(
            "TProgressbar",
            background=self.accent_color,
            troughcolor=self.surface_alt_color,
            borderwidth=0,
        )

        style.configure(
            "TCombobox",
            fieldbackground=self.field_bg_color,
            foreground=self.fg_color,
            insertcolor=self.fg_color,
            borderwidth=1,
            relief="solid",
            font=("Segoe UI", 10),
        )

        # Modern scrollbar styling used across tabs.
        style.configure(
            "Modern.Vertical.TScrollbar",
            background=self.scrollbar_bg_color,
            troughcolor=self.scrollbar_trough_color,
            bordercolor=self.scrollbar_border_color,
            arrowcolor=self.scrollbar_arrow_color,
            darkcolor=self.scrollbar_bg_color,
            lightcolor=self.scrollbar_bg_color,
            gripcount=0,
            width=10,
        )
        style.map(
            "Modern.Vertical.TScrollbar",
            background=[
                ("active", self.scrollbar_active_color),
                ("pressed", self.scrollbar_pressed_color),
            ],
            arrowcolor=[
                ("active", self.scrollbar_arrow_active_color),
                ("pressed", self.scrollbar_arrow_pressed_color),
            ],
        )

        style.configure(
            "TScale",
            background=self.bg_color,
            troughcolor=self.surface_alt_color,
            borderwidth=1,
            relief="solid",
        )
        style.configure("Horizontal.TScale", background=self.bg_color)

    def _setup_ui(self):
        """Build the full application UI: theme, header bar, notebook, tabs.

        Steps:
        1. Select the Tkinter 'clam' theme (falls back to 'default' on error).
        2. Resolve and apply the light/dark palette (saved preference,
           else the Windows app theme, else dark).
        3. Configure ttk styles, root background and the header bar with
           the light/dark toggle.
        4. Create the main notebook with five tabs: Home, Presets,
           Manual Configuration, Apps (Winget), History.
        5. Delegate to per-tab builder methods (_create_*_tab).
        """
        style = ttk.Style()
        try:
            style.theme_use("clam")  # Best cross-platform theming support
        except Exception:
            try:
                style.theme_use("default")  # Fallback if 'clam' unavailable
            except Exception:
                pass  # Last resort: keep whatever theme is already active
        self._ttk_style = style
        self._set_palette(self._initial_theme_name())
        self._configure_styles(style)
        self.root.configure(bg=self.bg_color)

        # ── Main container, header bar & notebook ────────────────────────
        self.main_frame = ttk.Frame(self.root)
        self.main_frame.pack(fill=tk.BOTH, expand=True, padx=15, pady=15)

        # App header bar (modern Fluent-style): title, version, theme toggle.
        header_bar = ttk.Frame(self.main_frame)
        header_bar.pack(fill=tk.X, pady=(0, 10))
        ttk.Label(
            header_bar, text="⚙ WinSet", style="Bold.TLabel", font=("Segoe UI", 13, "bold")
        ).pack(side=tk.LEFT)
        ttk.Label(
            header_bar, text=f"v{self._app_version}", style="Description.TLabel"
        ).pack(side=tk.LEFT, padx=(8, 0))
        self.theme_toggle_button = ttk.Button(
            header_bar, text="", command=self._toggle_theme
        )
        self.theme_toggle_button.pack(side=tk.RIGHT)
        self._update_theme_toggle_button()

        # Notebook widget provides the tabbed interface
        self.notebook = ttk.Notebook(self.main_frame)
        self.notebook.pack(fill=tk.BOTH, expand=True)

        # Create tab frames (content is built by the _create_*_tab methods)
        self.home_frame = ttk.Frame(self.notebook)
        self.presets_frame = ttk.Frame(self.notebook)
        self.manual_frame = ttk.Frame(self.notebook)
        self.apps_frame = ttk.Frame(self.notebook)
        self.history_frame = ttk.Frame(self.notebook)

        # Register tabs with the notebook
        self.notebook.add(self.home_frame, text="Home")
        self.notebook.add(self.presets_frame, text="Presets")
        self.notebook.add(self.manual_frame, text="Manual Configuration")
        self.notebook.add(self.apps_frame, text="Apps (Winget)")
        self.notebook.add(self.history_frame, text="History")

        # Fire _on_tab_changed whenever the user switches tabs
        # (used to refresh content and rebind scroll events)
        self.notebook.bind("<<NotebookTabChanged>>", self._on_tab_changed)

        # Build the content inside each tab
        self._create_home_tab()
        self._create_presets_tab()
        self._create_manual_tab()
        self._create_apps_tab()
        self._create_history_tab()

    def _create_home_tab(self):
        """Build the Home tab: welcome banner, quick actions, and system tools.

        Layout:
        - Welcome section with app name and description.
        - Quick Actions: export, import, create restore point.
        - System Tools: shortcuts to Control Panel, Services, MSConfig, etc.
        All content is placed inside a scrollable canvas.
        """
        # ── Scrollable container ─────────────────────────────────────────
        container = ttk.Frame(self.home_frame)
        container.pack(fill=tk.BOTH, expand=True)
        container.pack(fill=tk.BOTH, expand=True)

        # Scrollable content area
        scroll_frame = ttk.Frame(container)
        scroll_frame.pack(fill=tk.BOTH, expand=True)

        self.home_canvas = tk.Canvas(
            scroll_frame, highlightthickness=0, bg=self.bg_color
        )
        self._register_bg_widget(self.home_canvas)
        home_scroll = ttk.Scrollbar(
            scroll_frame,
            orient="vertical",
            command=self.home_canvas.yview,
            style="Modern.Vertical.TScrollbar",
        )
        self.home_scrollable = ttk.Frame(self.home_canvas)

        self.home_scrollable.bind(
            "<Configure>",
            lambda e: self.home_canvas.configure(
                scrollregion=self.home_canvas.bbox("all")
            ),
        )
        self.home_window_id = self.home_canvas.create_window(
            (0, 0), window=self.home_scrollable, anchor="nw"
        )
        self.home_canvas.configure(yscrollcommand=home_scroll.set)

        self.home_canvas.bind(
            "<Configure>",
            lambda e: self.home_canvas.itemconfigure(
                self.home_window_id, width=e.width
            ),
        )

        self.home_canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        home_scroll.pack(side=tk.RIGHT, fill=tk.Y)

        # Bind scroll events FIRST
        self._bind_home_scroll_events()

        # Content
        welcome_frame = ttk.LabelFrame(self.home_scrollable, text="Welcome", padding=20)
        welcome_frame.pack(fill=tk.X, padx=25, pady=(10, 15))

        welcome_label = ttk.Label(welcome_frame, text="WinSet", style="Header.TLabel")
        welcome_label.pack(anchor="w", pady=(0, 10))

        desc_label = ttk.Label(
            welcome_frame,
            text="Windows Configuration Toolkit\nEasily backup, restore, and optimize your Windows experience.",
            style="Description.TLabel",
            font=("Segoe UI", 11),
        )
        desc_label.pack(anchor="w", pady=(0, 15))

        actions_frame = ttk.LabelFrame(
            self.home_scrollable, text="Quick Actions", padding=20
        )
        actions_frame.pack(fill=tk.X, padx=25, pady=(0, 15))

        ttk.Button(
            actions_frame,
            text="📤 Export Settings",
            command=self.export_settings,
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            actions_frame,
            text="📥 Import Settings",
            command=self.import_settings,
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            actions_frame,
            text="🔄 Create Restore Point",
            command=self.create_restore_point,
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            actions_frame,
            text="📦 Backup Winget Apps",
            command=self.export_winget_apps,
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            actions_frame,
            text="📥 Restore Winget Apps",
            command=self.import_winget_apps,
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))

        tools_frame = ttk.LabelFrame(
            self.home_scrollable, text="System Tools", padding=20
        )
        tools_frame.pack(fill=tk.X, padx=25, pady=(0, 25))

        ttk.Button(
            tools_frame,
            text="⚙️ Control Panel",
            command=lambda: self.open_system_tool("control"),
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            tools_frame,
            text="🔧 Services",
            command=lambda: self.open_system_tool("services.msc"),
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            tools_frame,
            text="🖥️ MSConfig",
            command=lambda: self.open_system_tool("msconfig.exe"),
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            tools_frame,
            text="📁 Task Manager",
            command=lambda: self.open_system_tool("taskmgr"),
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            tools_frame,
            text="🔍 Programs & Features",
            command=lambda: self.open_system_tool("appwiz.cpl"),
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))
        ttk.Button(
            tools_frame,
            text="🌐 Network Settings",
            command=lambda: self.open_system_tool("ncpa.cpl"),
            width=20,
        ).pack(fill=tk.X, pady=(0, 10))

        # src/gui/main_window.py

    def _refresh_presets_tab(self):
        """Clear and rebuild the Presets tab content.

        This is called after creating the presets folder to refresh
        the preset list without stacking new UI widgets on top
        of existing ones.
        """
        # Destroy all existing widgets in the presets frame
        for widget in self.presets_frame.winfo_children():
            widget.destroy()

        # Reinitialize the scrolling infrastructure references
        self._create_presets_tab()

    def _create_presets_tab(self):
        """Build the Presets tab: standard and custom preset cards.

        Layout:
        - Header with "Create Custom Preset" button.
        - Help section explaining how custom presets work.
        - Standard Presets grid (Gaming, Developer, Privacy, Performance, Battery).
        - Custom Presets grid (user-created .preset.json files).
        Each preset is rendered as a card with title, description, and Apply button.
        """
        # ── Scrollable container ─────────────────────────────────────────
        tab_container = ttk.Frame(self.presets_frame)
        tab_container.pack(fill=tk.BOTH, expand=True)

        scroll_frame = ttk.Frame(tab_container)
        scroll_frame.pack(fill=tk.BOTH, expand=True)

        self.presets_canvas = tk.Canvas(
            scroll_frame, highlightthickness=0, bg=self.bg_color
        )
        self._register_bg_widget(self.presets_canvas)
        presets_scroll = ttk.Scrollbar(
            scroll_frame,
            orient="vertical",
            command=self.presets_canvas.yview,
            style="Modern.Vertical.TScrollbar",
        )
        self.presets_scrollable = ttk.Frame(self.presets_canvas)
        self.presets_scrollable.bind(
            "<Configure>",
            lambda e: self.presets_canvas.configure(
                scrollregion=self.presets_canvas.bbox("all")
            ),
        )
        self.presets_window_id = self.presets_canvas.create_window(
            (0, 0), window=self.presets_scrollable, anchor="nw"
        )
        self.presets_canvas.configure(yscrollcommand=presets_scroll.set)
        self.presets_canvas.bind(
            "<Configure>",
            lambda e: self.presets_canvas.itemconfigure(
                self.presets_window_id, width=e.width
            ),
        )

        self.presets_canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        presets_scroll.pack(side=tk.RIGHT, fill=tk.Y)

        container = ttk.Frame(self.presets_scrollable)
        container.pack(fill=tk.BOTH, expand=True, padx=25, pady=25)

        ttk.Label(container, text="Configuration Presets", style="Header.TLabel").pack(
            anchor="w", pady=(0, 20)
        )

        # Action Bar
        action_frame = ttk.Frame(container)
        action_frame.pack(fill=tk.X, pady=(0, 15))
        ttk.Button(
            action_frame,
            text="\u2795 Create Custom Preset",
            command=self.create_custom_preset,
            style="Accent.TButton",
        ).pack(side=tk.LEFT, padx=(0, 10))

        # Quick button to create presets folder or open it
        # Always show this button so users can easily add new presets
        def quick_create_folder():
            if self.preset_manager.ensure_user_presets_dir():
                # Open the folder in Explorer for easy file management
                folder_path = os.path.join(os.path.expanduser("~"), "Documents", "WinSet", "presets")
                try:
                    os.startfile(folder_path)
                except Exception:
                    pass
                messagebox.showinfo(
                    "Presets Folder",
                    "Presets folder opened:\n"
                    f"{folder_path}\n\n"
                    "Place your custom .preset.json files here.",
                )
                self._refresh_presets_tab()  # Refresh tab without stacking new UI
            else:
                messagebox.showerror("Error", "Failed to create presets folder.")

        ttk.Button(
            action_frame,
            text="[+] Create Presets Folder",
            command=quick_create_folder,
            style="TButton",
        ).pack(side=tk.LEFT)


        # Custom preset explanation
        help_frame = ttk.LabelFrame(
            container, text="How Custom Presets Work", padding=12
        )
        help_frame.pack(fill=tk.X, pady=(0, 20))

        redrafted_help = (
            "Custom presets allow you to save a specific collection of settings and apply them anytime as an overlay.\n\n"
            "• HOW IT WORKS: Presets only modify the settings saved inside them. Other settings remain untouched.\n"
            "• CREATE: Click 'Create Custom Preset' to select settings and set their values using your current system as a template.\n"
            "• SAVE & APPLY: Once created, you can apply settings immediately or save them to a file for later use.\n"
            "• ALTERNATIVES: Use 'Import Settings' in the Manual tab to load any WinSet JSON configuration directly.\n\n"
            "IMPORTANT: To use custom presets, you must first create the presets folder. The app will only read custom preset files from:\n"
            "➜ %USERPROFILE%\\Documents\\WinSet\\presets\n\n"
            "Create this folder manually, or use the 'Create Folder Now' button below if the folder doesn't exist yet."
        )

        ttk.Label(
            help_frame,
            text=redrafted_help,
            style="Description.TLabel",
            justify=tk.LEFT,
            wraplength=950,
        ).pack(anchor="w")

        # Standard Presets Section
        ttk.Label(
            container,
            text="Standard Presets",
            style="Bold.TLabel",
            font=("Segoe UI", 14, "bold"),
        ).pack(anchor="w", pady=(10, 10))

        standard_frame = ttk.Frame(container)
        standard_frame.pack(fill=tk.X, pady=(0, 20))

        # Custom Presets Section (Hidden if empty)
        custom_header = ttk.Frame(container)
        # Custom presets will be added here if found

        custom_frame = ttk.Frame(container)
        custom_frame.pack(fill=tk.X)

        # Categorize presets
        standard_presets = []
        custom_presets = []

        # Get all available presets from manager
        all_preset_ids = self.preset_manager.get_preset_list()

        # Define the built-in IDs we want in the standard section
        built_in_order = ["gaming", "developer", "privacy", "performance", "battery"]

        for pid in all_preset_ids:
            info = self.preset_manager.get_preset_info(pid)
            if not info:
                continue

            preset_card_data = {
                "id": pid,
                "title": info.get("name", pid),
                "desc": info.get("description", ""),
            }

            if self.preset_manager.is_builtin(pid) or pid in built_in_order:
                standard_presets.append(preset_card_data)
            else:
                custom_presets.append(preset_card_data)

        # Sort standard presets by defined order
        standard_presets.sort(
            key=lambda x: (
                built_in_order.index(x["id"]) if x["id"] in built_in_order else 99
            )
        )

        def render_presets(presets_list, parent_frame):
            for i, preset in enumerate(presets_list):
                row = i // 3
                col = i % 3

                # Card container
                card_outer = tk.Frame(parent_frame, bg=self.border_color, padx=1, pady=1)
                card_outer.grid(row=row, column=col, padx=10, pady=10, sticky="nsew")

                card = tk.Frame(card_outer, bg=self.surface_color)
                card.pack(fill=tk.BOTH, expand=True)

                accent_bar = tk.Frame(card, bg=self.accent_color, width=4)
                accent_bar.pack(side=tk.LEFT, fill=tk.Y)

                content = tk.Frame(card, bg=self.surface_color, padx=15, pady=15)
                content.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)

                ttk.Label(
                    content,
                    text=preset["title"],
                    font=("Segoe UI", 12, "bold"),
                    background=self.surface_color,
                ).pack(anchor="w", pady=(0, 5))
                ttk.Label(
                    content,
                    text=preset["desc"],
                    wraplength=180,
                    background=self.surface_color,
                    foreground=self.muted_color,
                ).pack(anchor="w", pady=(0, 15))

                btn_frame = tk.Frame(content, bg=self.surface_color)
                btn_frame.pack(fill=tk.X)
                ttk.Button(
                    btn_frame,
                    text="Apply Preset",
                    command=lambda p=preset["id"]: self.apply_preset(p),
                ).pack(side=tk.LEFT)

            for i in range(3):
                parent_frame.columnconfigure(i, weight=1)

        # Render Standard
        render_presets(standard_presets, standard_frame)

        # Render Custom if any
        if custom_presets:
            # Cosmetic Separator
            separator = ttk.Frame(container, height=2, style="Card.TFrame")
            separator.pack(fill=tk.X, pady=20)

            ttk.Label(
                container,
                text="Custom Presets",
                style="Bold.TLabel",
                font=("Segoe UI", 14, "bold"),
            ).pack(anchor="w", pady=(0, 10))

            custom_grid = ttk.Frame(container)
            custom_grid.pack(fill=tk.X)
            render_presets(custom_presets, custom_grid)

    def _create_manual_tab(self):
        """Build the Manual Configuration tab: search bar + scrollable setting rows.

        Layout:
        - Header with title and search entry field.
        - Scrollable canvas containing expandable setting rows.
        Settings are loaded from settings.json via SettingLoader and grouped by
        category.  Each row shows the setting name, current value, and an
        expand/collapse triangle that reveals the control options.
        """
        container = ttk.Frame(self.manual_frame)
        container.pack(fill=tk.BOTH, expand=True, padx=25, pady=25)

        # Header with search
        header_frame = ttk.Frame(container)
        header_frame.pack(fill=tk.X, pady=(0, 20))

        ttk.Label(
            header_frame, text="Manual Configuration", style="Header.TLabel"
        ).pack(side=tk.LEFT)

        self.search_var = tk.StringVar()
        search_frame = ttk.Frame(header_frame)
        search_frame.pack(side=tk.RIGHT)

        ttk.Label(search_frame, text="🔍 Search:").pack(side=tk.LEFT, padx=(0, 5))
        search_entry = ttk.Entry(search_frame, textvariable=self.search_var, width=30)
        search_entry.pack(side=tk.LEFT)

        # Scrollable settings area
        scroll_frame = ttk.Frame(container)
        scroll_frame.pack(fill=tk.BOTH, expand=True)

        self.manual_canvas = tk.Canvas(
            scroll_frame, highlightthickness=0, bg=self.bg_color
        )
        self._register_bg_widget(self.manual_canvas)
        manual_scroll = ttk.Scrollbar(
            scroll_frame,
            orient="vertical",
            command=self.manual_canvas.yview,
            style="Modern.Vertical.TScrollbar",
        )
        # Use tk.Frame instead of ttk.Frame for proper background color
        self.manual_scrollable = tk.Frame(self.manual_canvas, bg=self.bg_color)
        self._register_bg_widget(self.manual_scrollable)

        self.manual_scrollable.bind(
            "<Configure>",
            lambda e: self.manual_canvas.configure(
                scrollregion=self.manual_canvas.bbox("all")
            ),
        )
        self.manual_window_id = self.manual_canvas.create_window(
            (0, 0), window=self.manual_scrollable, anchor="nw"
        )
        self.manual_canvas.configure(yscrollcommand=manual_scroll.set)

        # Make the inner frame always match the canvas width (no wasted space)
        self.manual_canvas.bind(
            "<Configure>",
            lambda e: self.manual_canvas.itemconfigure(
                self.manual_window_id, width=e.width
            ),
        )

        self.manual_canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        manual_scroll.pack(side=tk.RIGHT, fill=tk.Y)

        # Bind events
        self._bind_scroll_events()
        search_entry.bind("<KeyRelease>", self._on_search)

        # Populate settings once at creation to cache the list
        self.refresh_manual_config()

    def _create_apps_tab(self):
        """Build the Apps (Winget) tab: backup/restore installed apps.

        Layout:
        - Availability line showing whether winget was found.
        - Export panel: writes winget_export.json plus a human-readable
          installed_apps_with_ids.txt beside it, optionally pinning the
          installed versions (--include-versions).
        - Import panel: opens a check/uncheck selection dialog, then
          restores a winget export .json natively, or a .txt list
          package-by-package (failures go to winget_reinstall_log.txt
          beside the list). Latest versions are installed by default.
          A restore point is created before importing, like settings
          import.
        """
        container = ttk.Frame(self.apps_frame)
        container.pack(fill=tk.BOTH, expand=True, padx=25, pady=25)

        ttk.Label(container, text="Installed Apps (Winget)", style="Header.TLabel").pack(
            anchor="w", pady=(0, 10)
        )
        ttk.Label(
            container,
            text=(
                "Back up every app installed through Winget (and the Microsoft "
                "Store) so a fresh Windows install can be restored with one import."
            ),
            style="Description.TLabel",
            wraplength=950,
            justify=tk.LEFT,
        ).pack(anchor="w", pady=(0, 15))

        self.winget_status_label = ttk.Label(container, text="")
        self.winget_status_label.pack(anchor="w", pady=(0, 20))
        self._refresh_apps_tab()

        export_frame = ttk.LabelFrame(container, text="Backup Apps", padding=20)
        export_frame.pack(fill=tk.X, pady=(0, 15))
        ttk.Checkbutton(
            export_frame,
            text="Pin exact installed versions (--include-versions) — "
            "may not restore on newer Windows",
            variable=self.winget_include_versions_var,
        ).pack(anchor="w", pady=(0, 10))
        ttk.Button(
            export_frame,
            text="📦 Export Installed Apps...",
            command=self.export_winget_apps,
            style="Accent.TButton",
        ).pack(anchor="w")
        ttk.Label(
            export_frame,
            text=(
                "Writes the winget export JSON you choose, plus "
                "installed_apps_with_ids.txt next to it."
            ),
            style="Description.TLabel",
        ).pack(anchor="w", pady=(10, 0))

        import_frame = ttk.LabelFrame(container, text="Restore Apps", padding=20)
        import_frame.pack(fill=tk.X, pady=(0, 15))
        ttk.Button(
            import_frame,
            text="📥 Import Apps...",
            command=self.import_winget_apps,
            style="Accent.TButton",
        ).pack(anchor="w")
        ttk.Label(
            import_frame,
            text=(
                "Accepts a winget export .json or an installed_apps_with_ids.txt "
                "list. You will be able to check/uncheck which apps to install; "
                "the latest available version of each is installed by default. "
                "A system restore point is created first. Failed installs "
                "are written to winget_reinstall_log.txt beside the file."
            ),
            style="Description.TLabel",
            wraplength=950,
            justify=tk.LEFT,
        ).pack(anchor="w", pady=(10, 0))

    def _refresh_apps_tab(self):
        """Update the Apps tab line showing whether winget is available."""
        if not hasattr(self, "winget_status_label"):
            return
        if self.winget_manager.is_available:
            self.winget_status_label.config(
                text=f"✓ winget found: {self.winget_manager.winget_path}"
            )
        else:
            self.winget_status_label.config(
                text="✗ winget not found — install 'App Installer' from the "
                "Microsoft Store to use app backup/restore."
            )

    def _winget_unavailable(self):
        """Show an error if winget is missing; return True when unavailable."""
        if self.winget_manager.is_available:
            return False
        messagebox.showerror(
            "Winget Not Found",
            "winget was not found on this system.\n\nInstall 'App Installer' "
            "from the Microsoft Store, then try again.",
        )
        self._refresh_apps_tab()
        return True

    def export_winget_apps(self):
        """Export installed apps to a winget JSON file (+ readable .txt).

        Runs in a background thread (see run_async) to keep the UI
        responsive while winget enumerates installed packages.
        """
        if self._winget_unavailable():
            return
        file_path = filedialog.asksaveasfilename(
            defaultextension=".json",
            filetypes=[("Winget export JSON", "*.json")],
            initialfile="winget_export.json",
            title="Save Winget Export",
        )
        if not file_path:
            return

        include_versions = self.winget_include_versions_var.get()

        def task():
            self.update_status("Exporting installed apps...", 0.3)
            result = self.winget_manager.export_apps(
                file_path, include_versions=include_versions
            )
            self.update_status("Export Complete" if result.success else "Export Failed", 1.0)
            if result.success:
                messagebox.showinfo(
                    "Winget Export Complete",
                    f"{result.message}\n\n"
                    f"JSON: {result.output_path}\n"
                    f"List: {result.text_path}",
                )
            else:
                messagebox.showerror("Winget Export Failed", result.message)

        self.run_async(task)

    def import_winget_apps(self):
        """Restore apps from a winget export .json or an installed-apps .txt.

        Parses the chosen file, then opens the selection dialog so the
        user can check/uncheck apps to add. Confirming creates a
        restore point and installs in a background thread -- natively
        for .json, per-package for .txt so failures land in
        winget_reinstall_log.txt.
        """
        if self._winget_unavailable():
            return
        file_path = filedialog.askopenfilename(
            filetypes=[
                ("Winget export / app list", "*.json *.txt"),
                ("Winget export JSON", "*.json"),
                ("Installed apps list", "*.txt"),
            ],
            title="Import Winget Apps",
        )
        if not file_path:
            return

        path = Path(file_path)
        try:
            if path.suffix.lower() == ".json":
                packages = load_winget_export(path)
            elif path.suffix.lower() == ".txt":
                packages = load_installed_list(path)
            else:
                messagebox.showerror(
                    "Import Error", "Choose a .json winget export or a .txt app list."
                )
                return
        except Exception as e:
            messagebox.showerror("Import Error", f"Could not read that file:\n{e}")
            return

        if not packages:
            messagebox.showwarning("Import Error", "No packages found in that file.")
            return

        self._show_winget_import_selection_dialog(path, packages)

    def _show_winget_import_selection_dialog(self, path, packages):
        """Let the user check/uncheck which apps from a backup to install.

        Mirrors _show_import_selection_dialog for settings: packages
        are grouped by source with a checkbox each (all checked by
        default), plus Select All / Deselect All and a live
        "N of M selected" count. Versions are deliberately not shown
        or used by default -- the latest available version of each
        selected app is installed, so the backup restores cleanly on
        a newer Windows version; "Use pinned versions" is an opt-in.
        Confirming hands the selection to _run_winget_import().
        """
        dialog = tk.Toplevel(self.root)
        dialog.title(f"Import Apps: {path.name}")
        dialog.geometry("640x640")
        dialog.transient(self.root)
        dialog.grab_set()
        dialog.configure(bg=self.bg_color)
        self.center_dialog(dialog)

        header = ttk.Frame(dialog, padding=15)
        header.pack(fill=tk.X)
        ttk.Label(header, text="Select Apps to Install", style="Header.TLabel").pack(
            anchor="w"
        )
        ttk.Label(
            header,
            text=f"File: {path.name}",
            style="Description.TLabel",
        ).pack(anchor="w")

        content = ttk.Frame(dialog, padding=(15, 0, 15, 15))
        content.pack(fill=tk.BOTH, expand=True)

        canvas = tk.Canvas(content, highlightthickness=0, bg=self.bg_color)
        scrollbar = ttk.Scrollbar(
            content, orient="vertical", command=canvas.yview,
            style="Modern.Vertical.TScrollbar",
        )
        scrollable = ttk.Frame(canvas)
        canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)
        canvas.configure(yscrollcommand=scrollbar.set)
        window_id = canvas.create_window((0, 0), window=scrollable, anchor="nw")
        scrollable.bind(
            "<Configure>",
            lambda e: canvas.configure(scrollregion=canvas.bbox("all")),
        )
        canvas.bind(
            "<Configure>",
            lambda e: canvas.itemconfigure(window_id, width=e.width),
        )

        def _on_wheel(event):
            canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

        canvas.bind("<MouseWheel>", _on_wheel)
        scrollable.bind("<MouseWheel>", _on_wheel)
        dialog.bind("<MouseWheel>", _on_wheel)

        footer = ttk.Frame(dialog, padding=15)
        footer.pack(fill=tk.X)

        count_label = ttk.Label(footer, text="")
        count_label.pack(side=tk.RIGHT, padx=(0, 10))

        def update_count(*_args):
            selected = sum(1 for var, _pkg in vars_map.values() if var.get())
            count_label.config(text=f"{selected} of {len(packages)} selected")

        # Group by source, preserving the order sources appear in.
        by_source = {}
        for pkg in packages:
            by_source.setdefault(pkg.source or "unknown", []).append(pkg)

        vars_map = {}
        for source, pkgs in by_source.items():
            heading = (
                "Microsoft Store (msstore)"
                if source == "msstore"
                else source.title()
                if source != "unknown"
                else "No source"
            )
            ttk.Label(
                scrollable, text=heading, style="Bold.TLabel"
            ).pack(anchor="w", pady=(10, 2), padx=5)
            for pkg in pkgs:
                row = ttk.Frame(scrollable)
                row.pack(fill=tk.X, padx=15, pady=2)
                var = tk.BooleanVar(value=True)
                var.trace_add("write", update_count)
                # Keyed by identity: the same id may appear per source.
                vars_map[id(pkg)] = (var, pkg)
                ttk.Checkbutton(row, text=pkg.package_id, variable=var).pack(
                    anchor="w"
                )
        update_count()

        pinned_var = tk.BooleanVar(value=False)
        ttk.Checkbutton(
            footer,
            text="Use pinned versions from the backup (default: latest)",
            variable=pinned_var,
        ).pack(anchor="w", pady=(0, 8))

        def toggle_all(state):
            for var, _pkg in vars_map.values():
                var.set(state)

        btn_row = ttk.Frame(footer)
        btn_row.pack(fill=tk.X)
        ttk.Button(btn_row, text="Select All", command=lambda: toggle_all(True)).pack(
            side=tk.LEFT, padx=(0, 5)
        )
        ttk.Button(
            btn_row, text="Deselect All", command=lambda: toggle_all(False)
        ).pack(side=tk.LEFT, padx=(0, 5))
        ttk.Button(btn_row, text="Cancel", command=dialog.destroy).pack(side=tk.RIGHT)

        def apply():
            selected = [pkg for var, pkg in vars_map.values() if var.get()]
            if not selected:
                messagebox.showwarning(
                    "No Apps Selected",
                    "Check at least one app to install.",
                    parent=dialog,
                )
                return
            ignore_versions = not pinned_var.get()
            version_note = (
                "the latest available version of each app will be installed"
                if ignore_versions
                else "the versions pinned in the backup will be installed"
            )
            if not messagebox.askyesno(
                "Confirm App Restore",
                f"Install {len(selected)} selected app(s) from {path.name}?\n\n"
                f"• {version_note}.\n"
                "• A system restore point will be created first.\n"
                "• This can take a while for large lists.",
                parent=dialog,
            ):
                return
            dialog.destroy()
            self._run_winget_import(path, selected, ignore_versions)

        ttk.Button(
            btn_row, text="Install Selected", style="Accent.TButton", command=apply
        ).pack(side=tk.RIGHT, padx=(0, 5))

    def _run_winget_import(self, path, selected_packages, ignore_versions):
        """Create a restore point, then install the selected apps async."""

        def task():
            self.update_status("Creating Restore Point...", 0.1)
            self.backup_manager.create_restore_point(
                "WinSet Before Winget Import"
            )

            def progress(index, total, pkg):
                self.update_status(
                    f"Installing {pkg.package_id} ({index}/{total})...",
                    0.1 + 0.9 * (index / total),
                )

            self.update_status("Importing apps...", 0.2)
            result = self.winget_manager.import_apps(
                path,
                ignore_versions=ignore_versions,
                progress_callback=progress,
                packages=selected_packages,
            )
            self.update_status("Import Complete" if result.success else "Import Finished With Errors", 1.0)
            if result.success:
                messagebox.showinfo("Winget Import Complete", result.message)
            else:
                messagebox.showerror(
                    "Winget Import Finished With Errors",
                    f"{result.message}\n\nInstalled: {len(result.succeeded)}"
                    f"\nFailed: {len(result.failed)}"
                    + (f"\nLog: {result.log_path}" if result.log_path else ""),
                )

        self.run_async(task)

    def _create_history_tab(self):
        """Build the History tab: a treeview of all recorded setting changes.

        Layout:
        - Header with title and Refresh button.
        - Treeview showing columns: Timestamp, Setting, Old Value, New Value.
        - Footer with "Revert Selected Change" button.
        Data is sourced from the HistoryManager SQLite database.
        """
        container = ttk.Frame(self.history_frame)
        container.pack(fill=tk.BOTH, expand=True, padx=25, pady=25)

        header_frame = ttk.Frame(container)
        header_frame.pack(fill=tk.X, pady=(0, 20))
        ttk.Label(header_frame, text="Change History", style="Header.TLabel").pack(
            side=tk.LEFT
        )
        ttk.Button(
            header_frame, text="🔄 Refresh", command=self._refresh_history_tab
        ).pack(side=tk.RIGHT)

        tree_frame = ttk.Frame(container)
        tree_frame.pack(fill=tk.BOTH, expand=True)

        cols = ("Timestamp", "Setting", "Old Value", "New Value")
        self.history_tree = ttk.Treeview(tree_frame, columns=cols, show="headings")
        self._configure_history_tree_style()

        for col in cols:
            self.history_tree.heading(col, text=col)
        self.history_tree.column("Timestamp", width=160, anchor="w")
        self.history_tree.column("Setting", width=250, anchor="w")
        self.history_tree.column("Old Value", width=200, anchor="w")
        self.history_tree.column("New Value", width=200, anchor="w")

        scrollbar = ttk.Scrollbar(
            tree_frame,
            orient="vertical",
            command=self.history_tree.yview,
            style="Modern.Vertical.TScrollbar",
        )
        self.history_tree.configure(yscrollcommand=scrollbar.set)

        self.history_tree.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)

        footer_frame = ttk.Frame(container)
        footer_frame.pack(fill=tk.X, pady=(15, 0))
        ttk.Button(
            footer_frame,
            text="↩️ Revert Selected Change",
            command=self._revert_selected_change,
            style="Accent.TButton",
        ).pack(side=tk.LEFT)
        ttk.Label(
            footer_frame,
            text="Note: History logging is currently active for the Manual Configuration tab only.",
            style="Description.TLabel",
        ).pack(side=tk.RIGHT)

    def _refresh_history_tab(self):
        """Clear and reload the history treeview with the latest data.

        Fetches up to 100 recent changes from HistoryManager and inserts
        them into the treeview with alternating row colours.
        """
        if not hasattr(self, "history_tree"):
            return

        for i in self.history_tree.get_children():
            self.history_tree.delete(i)

        history_data = self.history_manager.get_history()
        for count, item in enumerate(history_data):
            tag = "evenrow" if count % 2 == 0 else "oddrow"
            self.history_tree.insert(
                "", "end", iid=item[0], values=item[1:], tags=(tag,)
            )

    def _revert_selected_change(self):
        """Revert the currently selected change in the history treeview.

        Reads the change details (hive, key_path, value_name, value_type, old_value)
        from HistoryManager, converts the old value back to its native type, and
        writes it to the Registry via RegistryHandler.
        """
        if not hasattr(self, "history_tree"):
            return
        selected_items = self.history_tree.selection()
        if not selected_items:
            messagebox.showwarning(
                "No Selection", "Please select a change from the list to revert."
            )
            return

        change_id = selected_items[0]
        details = self.history_manager.get_change_details(int(change_id))

        if not details:
            messagebox.showerror(
                "Error", "Could not retrieve change details to perform revert."
            )
            return

        hive, key_path, value_name, value_type, old_value_str = details

        if messagebox.askyesno(
            "Confirm Revert",
            f"Are you sure you want to revert the change to '{value_name}'?",
        ):
            # Convert old_value back to its original type
            final_val = old_value_str
            if old_value_str != "N/A":
                if value_type == "REG_DWORD":
                    try:
                        final_val = int(old_value_str)
                    except (ValueError, TypeError):
                        messagebox.showerror(
                            "Revert Error",
                            f"Cannot convert old value '{old_value_str}' to an integer for REG_DWORD.",
                        )
                        return

            if self.registry_handler.write_value(
                hive, key_path, value_name, value_type, final_val
            ):
                messagebox.showinfo("Success", f"Successfully reverted '{value_name}'.")
                self._refresh_history_tab()
            else:
                messagebox.showerror(
                    "Error",
                    f"Failed to write to the registry to revert '{value_name}'.",
                )

    def _bind_home_scroll_events(self):
        """Rebind mouse-wheel scrolling for the Home tab canvas.

        The Home tab uses a Canvas + inner Frame pattern for scrolling.
        This method ensures the wheel event is captured on the canvas,
        the outer frame, and the scrollable inner frame so scrolling
        works regardless of where the cursor is within the tab.
        """
        self.home_canvas.bind("<MouseWheel>", self._on_home_mouse_wheel)
        self.home_frame.bind("<MouseWheel>", self._on_home_mouse_wheel)
        self.home_scrollable.bind("<MouseWheel>", self._on_home_mouse_wheel)

        # Also bind to the main window for global scroll handling
        self.root.bind("<MouseWheel>", self._on_global_mouse_wheel)

    def _bind_presets_scroll_events(self):
        """Rebind mouse-wheel scrolling for the Presets tab canvas.

        Guards each bind with winfo_exists() because the widgets may be
        destroyed during a tab rebuild or application shutdown.
        """
        if self.presets_canvas and self.presets_canvas.winfo_exists():
            self.presets_canvas.bind("<MouseWheel>", self._on_presets_mouse_wheel)
        if self.presets_frame and self.presets_frame.winfo_exists():
            self.presets_frame.bind("<MouseWheel>", self._on_presets_mouse_wheel)
        if self.presets_scrollable and self.presets_scrollable.winfo_exists():
            self.presets_scrollable.bind("<MouseWheel>", self._on_presets_mouse_wheel)

    def _bind_scroll_events(self):
        """Bind mouse-wheel scrolling for the Manual tab and all sub-tabs.

        Called once during _create_manual_tab and again whenever settings
        are refreshed (via _rebind_scroll_events).  Also ensures the
        notebook and main_frame forward wheel events to the active tab.
        """
        # Manual tab: bind canvas, frame, and scrollable inner frame
        self.manual_canvas.bind("<MouseWheel>", self._on_mouse_wheel)
        self.manual_frame.bind("<MouseWheel>", self._on_mouse_wheel)
        self.manual_scrollable.bind("<MouseWheel>", self._on_mouse_wheel)

        # Delegate Home and Presets tab bindings to their dedicated methods
        self._bind_home_scroll_events()
        self._bind_presets_scroll_events()

        # Global bindings: notebook and main frame forward wheel to active tab
        self.notebook.bind("<MouseWheel>", self._on_global_mouse_wheel)
        self.main_frame.bind("<MouseWheel>", self._on_global_mouse_wheel)
        # Rebind when the manual canvas is mapped (shown) to capture new children
        self.manual_canvas.bind("<Map>", self._rebind_scroll_events)

    def _rebind_scroll_events(self, event=None):
        """Recursively rebind mouse-wheel events after widgets are added/removed.

        Called via the <Map> event on the manual canvas and after
        refresh_manual_config rebuilds the setting rows.  Ensures that
        newly created widgets (e.g. expanded option frames) also respond
        to mouse-wheel scrolling.
        """

        def bind_recursive(widget):
            widget.bind("<MouseWheel>", self._on_mouse_wheel)
            for child in widget.winfo_children():
                bind_recursive(child)

        bind_recursive(self.manual_scrollable)

        # For home tab, just rebind the main containers
        if self.home_scrollable:
            self.home_scrollable.bind("<MouseWheel>", self._on_home_mouse_wheel)
        if self.presets_scrollable:
            self.presets_scrollable.bind("<MouseWheel>", self._on_presets_mouse_wheel)

    def _on_global_mouse_wheel(self, event):
        """Route mouse-wheel events to the currently active tab.

        Determines which tab is selected and delegates to the appropriate
        per-tab scroll handler.  This ensures scrolling works even when
        the cursor is over the notebook tabs or main frame margins.
        """
        selected_tab = self.notebook.tab(self.notebook.select(), "text")
        if "Manual Configuration" in selected_tab:
            self._on_mouse_wheel(event)
        elif "Home" in selected_tab:
            self._on_home_mouse_wheel(event)
        elif "Presets" in selected_tab:
            self._on_presets_mouse_wheel(event)
        elif "History" in selected_tab:
            if self.history_tree and self.history_tree.winfo_exists():
                self.history_tree.yview_scroll(int(-1 * (event.delta / 120)), "units")

    def _on_tab_changed(self, event):
        """Handle tab change events by refreshing content and rebinding scroll events.

        Each tab has different refresh requirements:
        - Manual: rebind scroll events (content is cached).
        - Home/Presets: rebind scroll events (content is static).
        - History: reload the treeview from the SQLite database.
        """
        selected_tab = self.notebook.tab(self.notebook.select(), "text")
        if "Manual Configuration" in selected_tab:
            self.root.after(100, self._rebind_scroll_events)
        elif "Home" in selected_tab:
            # Rebind home tab scroll events when switching to home tab
            self.root.after(100, self._bind_home_scroll_events)
        elif "Presets" in selected_tab:
            self.root.after(100, self._bind_presets_scroll_events)
        elif "Apps (Winget)" in selected_tab:
            self._refresh_apps_tab()
        elif "History" in selected_tab:
            self._refresh_history_tab()

    def _on_search(self, event):
        """Rebuild the Manual Configuration setting rows when the search query changes.

        Uses a timer to debounce the search and prevent UI lag during typing.
        """
        if hasattr(self, '_search_timer'):
            self.root.after_cancel(self._search_timer)
        self._search_timer = self.root.after(300, self.refresh_manual_config)

    def _on_mouse_wheel(self, event):
        """Scroll the Manual Configuration canvas in response to mouse wheel.

        The factor of 120 is the standard Windows wheel-delta unit;
        negating it makes positive delta scroll down (natural scrolling).
        """
        if self.manual_canvas.winfo_exists():
            self.manual_canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

    def _on_home_mouse_wheel(self, event):
        """Scroll the Home tab canvas in response to mouse wheel."""
        if self.home_canvas and self.home_canvas.winfo_exists():
            self.home_canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

    def _on_presets_mouse_wheel(self, event):
        """Scroll the Presets tab canvas in response to mouse wheel."""
        if self.presets_canvas and self.presets_canvas.winfo_exists():
            self.presets_canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

    def refresh_manual_config(self):
        """Rebuild all setting rows in the Manual Configuration tab.

        Called when:
        - The user switches to the Manual tab.
        - The search query changes (via _on_search).

        Steps:
        1. Destroy all existing widgets in the scrollable frame.
        2. Read the current search query (case-insensitive).
        3. Iterate over categories and their settings, filtering by search.
        4. For each matching setting, create an expandable _create_setting_row.
        5. Rebind scroll events so new widgets respond to the mouse wheel.
        """
        print(
            f"DEBUG: refresh_manual_config called, categories: {len(self.setting_loader.get_categories())}"
        )
        # Clear existing setting rows before rebuilding
        for widget in self.manual_scrollable.winfo_children():
            widget.destroy()

        search_query = self.search_var.get().lower()
        self.manual_vars = {}
        self.manual_row_widgets = {}

        for category in self.setting_loader.get_categories():
            settings = self.setting_loader.get_settings_for_category(category)
            filtered = [
                s
                for s in settings
                if search_query in s.name.lower()
                or search_query in (s.description or "").lower()
            ]

            if not filtered:
                continue
            print(
                f"DEBUG: Adding category {category.name} with {len(filtered)} settings"
            )

            # Category header (flat, modern; avoids LabelFrame shading)
            category_container = tk.Frame(self.manual_scrollable, bg=self.bg_color)
            category_container.pack(fill=tk.X, pady=(14, 6), padx=10)

            ttk.Label(
                category_container,
                text=category.value.replace("_", " ").title(),
                style="Bold.TLabel",
            ).pack(anchor="w")
            ttk.Separator(category_container, orient="horizontal").pack(
                fill=tk.X, pady=(6, 0)
            )

            category_frame = tk.Frame(self.manual_scrollable, bg=self.bg_color)
            category_frame.pack(fill=tk.X, pady=(6, 0), padx=10)

            for i, setting in enumerate(filtered):
                self._create_setting_row(category_frame, setting)

        self.root.after(50, self._rebind_scroll_events)

    def _get_cached_registry_value(self, setting):
        """Retrieve a registry value from cache, or read it from the system if not cached."""
        cache_key = (setting.hive, setting.key_path, setting.value_name)
        if cache_key not in self.registry_cache:
            self.registry_cache[cache_key] = self.registry_handler.read_value(
                *cache_key
            )
        return self.registry_cache[cache_key]

    def _create_setting_row(self, parent, setting, is_alt=False):
        """Create an expandable row for a single setting in the Manual Configuration tab.

        Each row consists of:
        - A clickable header with an expand/collapse triangle, the setting name,
          and the current registry value displayed in user-friendly form.
        - A collapsible options panel (hidden by default) that contains the
          appropriate control widget: slider, text entry, button group, or
          simple enable/disable buttons.

        The row is stored in self.manual_row_widgets[setting_id] so that
        _update_row_selection_state can refresh it after a value change.

        Args:
            parent: The tk.Frame to pack this row into.
            setting: A RegistrySetting model object with hive, key_path, etc.
            is_alt: Unused; reserved for alternating row backgrounds.
        """
        bg = self.bg_color
        row_frame = tk.Frame(parent, bg=bg)
        row_frame.pack(fill=tk.X, pady=0)  # Remove pady to make shading more continuous

        # Setting container with padding
        inner_row = tk.Frame(row_frame, bg=bg, padx=10, pady=8)
        inner_row.pack(fill=tk.X)

        # Check current state using cache to prevent UI lag
        current_val = self._get_cached_registry_value(setting)

        # Setting name (clickable)
        setting_id = f"setting_{setting.id}"
        is_expanded = self.expanded_setting_id == setting_id

        # Create expandable setting frame
        setting_frame = tk.Frame(inner_row, bg=bg)
        setting_frame.pack(fill=tk.X)

        # Header with triangle and name
        header_frame = tk.Frame(setting_frame, bg=bg)
        header_frame.pack(fill=tk.X)

        # Triangle indicator
        triangle = "▼" if is_expanded else "▶"
        triangle_label = tk.Label(
            header_frame,
            text=triangle,
            font=("Segoe UI", 10),
            foreground=self.accent_color,
            bg=bg,
        )
        triangle_label.pack(side=tk.LEFT, padx=(0, 8))

        # Setting name
        name_label = tk.Label(
            header_frame,
            text=setting.name,
            font=("Segoe UI", 11, "bold"),
            foreground=self.fg_color,
            bg=bg,
            cursor="hand2",
        )
        name_label.pack(side=tk.LEFT)

        # Current value display (user-friendly)
        friendly_label = self._get_friendly_label_for_value(setting, current_val)
        current_value_label = tk.Label(
            header_frame,
            text=f"Current: {friendly_label}",
            font=("Segoe UI", 10),
            foreground=self.accent_color,
            bg=bg,
        )
        current_value_label.pack(side=tk.LEFT, padx=(10, 0))

        # Bind click event to toggle expansion
        for widget in [triangle_label, name_label]:
            widget.bind(
                "<Button-1>",
                lambda e, sid=setting_id: self._toggle_setting_expansion(sid),
            )

        # Options container for the indented content and guide line
        options_container = tk.Frame(setting_frame, bg=bg)

        # Vertical guide line (muted color)
        # Aligns with the center of the triangle (approx 6px from left)
        guide_line = tk.Frame(options_container, bg=self.guide_color, width=1)
        guide_line.pack(side=tk.LEFT, fill=tk.Y, padx=(6, 0), pady=(0, 10))

        options_frame = tk.Frame(options_container, bg=bg)
        options_frame.pack(
            side=tk.LEFT, fill=tk.BOTH, expand=True, padx=(34, 0), pady=(12, 0)
        )

        if is_expanded:
            options_container.pack(fill=tk.X, padx=(0, 20))
            # Re-bind mouse events to this new container
            options_container.bind("<MouseWheel>", self._on_mouse_wheel)

        # Parse setting options
        options = self._parse_setting_options(setting, current_val)

        buttons = []
        slider_var = None
        checkbox_vars = None

        if self._should_use_checkboxes(setting):
            checkbox_vars = self._create_checkbox_controls(
                options_frame, setting, current_val, setting_id
            )
        elif self._should_use_slider(setting, options):
            slider_var = self._create_slider_control(
                options_frame, setting, current_val, options, setting_id
            )
        elif self._should_use_text_entry(setting, options):
            buttons = self._create_text_control(
                options_frame, setting, current_val, options, setting_id
            )
        elif len(options) > 2:
            buttons = self._create_button_controls(
                options_frame, setting, current_val, options, setting_id
            )
        else:
            buttons = self._create_simple_controls(
                options_frame, setting, current_val, options, setting_id
            )

        if setting.description:
            desc_lbl = tk.Label(
                options_frame,
                text=setting.description,
                font=("Segoe UI", 10),
                foreground=self.muted_color,
                bg=bg,
                wraplength=700,
                justify=tk.LEFT,
            )
            desc_lbl.pack(anchor="w", pady=(8, 0))

        # Add system settings link for complex settings
        if self._should_show_system_settings_link(setting):
            link_frame = tk.Frame(options_frame, bg=bg)
            link_frame.pack(anchor="w", pady=(8, 0))

            link_btn = self._create_system_settings_link(link_frame, setting)
            link_btn.pack(side=tk.LEFT)

            # Add tooltip explaining the link
            self._create_tooltip(
                link_btn, f"Open Windows Settings to manage {setting.name}"
            )

        self.manual_row_widgets[setting_id] = {
            "setting": setting,
            "triangle": triangle_label,
            "options_frame": options_container,  # Store the container for pack/forget
            "buttons": buttons,
            "slider_var": slider_var,
            "checkbox_vars": checkbox_vars,
            "current_value_label": current_value_label,
        }

    def _should_use_slider(self, setting, options):
        """Determine if setting should use slider control"""
        if getattr(setting, "is_range", False):
            return True

        # Exclude specific settings from slider treatment - these should use buttons
        exclude_from_slider = [
            "wallpaperstyle",  # Wallpaper Style - discrete options, not a range
            "taskbarglomlevel",  # Taskbar button grouping
            "mmtaskbarmode",  # Multi-monitor taskbar
            "searchboxtaskbarmode",  # Search box appearance
            "launchto",  # File Explorer default location
            "autoscroll",  # Auto-scroll in IE/Edge
            "dragfullwindows",  # Drag full windows
            "listviewshadow",  # Show shadows under windows
            "showinfotip",  # Show pop-up descriptions
            "taskbartransparency",  # Taskbar transparency
            "enabletransparency",  # General transparency
            "colorprevalence",  # Accent color settings
            "settings",  # REG_BINARY settings like taskbar position
        ]

        setting_name_lower = str(setting.value_name).lower()
        setting_display_name_lower = str(setting.name).lower()

        if any(term in setting_name_lower for term in exclude_from_slider):
            return False

        # Only use sliders for real numeric ranges (e.g. "1-20") or known range settings.
        values = getattr(setting, "values", None)

        # If values is a dictionary, check if it's a range (numeric keys)
        if isinstance(values, dict):
            # Check if all keys are numeric (indicating a range)
            try:
                keys = [int(k) for k in values.keys()]
                # Don't use slider for small discrete option sets (<= 5 options)
                if len(keys) <= 5:
                    return False
                # More than 5 numeric options suggest a range/slider
                if len(keys) > 5:
                    return True
            except ValueError:
                pass
            return False

        # For string values, check for range patterns
        if isinstance(values, str):
            # Match things like "1-20" or "0 - 100" or "400 (fast) - 900 (slow)"
            import re

            if re.search(r"\b\d+\s*.*?-.*?\s*\d+\b", values):
                return True

        # Known registry-backed ranges and specific settings
        # Mouse sensitivity and speed settings
        if any(
            term in setting_name_lower for term in ["mousesensitivity", "mousespeed"]
        ):
            return True
        if (
            "mouse speed" in setting_display_name_lower
            or "mouse sensitivity" in setting_display_name_lower
        ):
            return True

        # Double-click speed
        if (
            "doubleclickspeed" in setting_name_lower
            or "double-click speed" in setting_display_name_lower
        ):
            return True

        return False

    def _should_use_text_entry(self, setting, options):
        """Determine if setting should use simple text entry control"""
        if self._should_use_slider(setting, options):
            return False
        if len(options) > 0:
            return False
        return True

    def _should_use_checkboxes(self, setting):
        """Determine if setting should use checkbox controls (REG_BINARY + option_hints)"""
        if setting.value_type != "REG_BINARY":
            return False
        if not hasattr(setting, "option_hints") or not setting.option_hints:
            return False
        return True

    def _create_checkbox_controls(self, parent, setting, current_val, setting_id):
        """Create checkbox controls for REG_BINARY setting with option_hints"""
        import re
        import binascii
        import struct

        # Parse current binary value to determine which bits are set
        bit_state = {}
        if current_val:
            try:
                if isinstance(current_val, str):
                    hex_str = current_val.replace(" ", "")
                    binary_data = binascii.unhexlify(hex_str)
                elif isinstance(current_val, (bytes, bytearray)):
                    binary_data = current_val
                else:
                    binary_data = None

                if binary_data:
                    padded = binary_data.ljust(4, b'\x00')
                    int_value = struct.unpack('<I', padded[:4])[0]
                    for bit in range(32):
                        bit_state[bit] = (int_value & (1 << bit)) != 0
            except Exception:
                pass

        # Store current binary value for later use
        setting._current_binary_value = current_val

        # Create checkboxes for each option in option_hints
        checkbox_vars = {}
        options_frame = ttk.Frame(parent)
        options_frame.pack(fill=tk.X, pady=(0, 10))

        ttk.Label(options_frame, text="Options:", style="Description.TLabel").pack(
            anchor="w", pady=(0, 5)
        )

        # Sort options by bit number extracted from description
        sorted_options = []
        for option_name, description in setting.option_hints.items():
            bit_match = re.search(r'Bit\s*(\d+)', description, re.IGNORECASE)
            if bit_match:
                bit_num = int(bit_match.group(1))
                sorted_options.append((bit_num, option_name, description))
        sorted_options.sort(key=lambda x: x[0])

        for bit_num, option_name, description in sorted_options:
            var = tk.BooleanVar(value=bit_state.get(bit_num, False))
            checkbox_vars[bit_num] = var

            cb_frame = tk.Frame(options_frame, bg=self.bg_color)
            cb_frame.pack(fill=tk.X, pady=2)

            cb = tk.Checkbutton(
                cb_frame,
                text=option_name,
                variable=var,
                bg=self.bg_color,
                fg=self.fg_color,
                selectcolor=self.bg_color,
                activebackground=self.bg_color,
                font=("Segoe UI", 10),
                cursor="hand2",
            )
            cb.pack(anchor="w")

            if description:
                self._create_tooltip(cb, description)

        def apply_checkboxes():
            self._apply_checkbox_value(setting, checkbox_vars, setting_id)

        ttk.Button(
            options_frame,
            text="Apply Selected Options",
            command=apply_checkboxes,
            style="Accent.TButton",
        ).pack(anchor="w", pady=(10, 0))

        return checkbox_vars

    def _apply_checkbox_value(self, setting, checkbox_vars, setting_id):
        """Apply checkbox settings by constructing new binary value"""
        # Read the current full binary value from registry to preserve all bytes
        current_val = self.registry_handler.read_value(
            setting.hive, setting.key_path, setting.value_name
        )

        # Start with the full current binary data, or empty if not present
        if current_val:
            if isinstance(current_val, str):
                hex_str = current_val.replace(" ", "")
                full_data = bytearray(binascii.unhexlify(hex_str))
            elif isinstance(current_val, (bytes, bytearray)):
                full_data = bytearray(current_val)
            else:
                full_data = bytearray(4)
        else:
            full_data = bytearray(4)

        # Ensure we have at least 4 bytes to work with
        while len(full_data) < 4:
            full_data.append(0)

        # Modify only the first 4 bytes based on checkbox states
        int_value = struct.unpack('<I', full_data[:4])[0]

        for bit_num, var in checkbox_vars.items():
            if var.get():
                int_value |= (1 << bit_num)
            else:
                int_value &= ~(1 << bit_num)

        # Update the first 4 bytes with the new value
        full_data[:4] = struct.pack('<I', int_value)

        if self.registry_handler.write_value(
            setting.hive, setting.key_path, setting.value_name,
            setting.value_type, bytes(full_data)
        ):
            if setting_id in self.manual_row_widgets:
                row_data = self.manual_row_widgets[setting_id]
                if 'current_value_label' in row_data:
                    friendly_label = self._get_friendly_label_for_value(setting, bytes(full_data))
                    row_data['current_value_label'].config(
                        text=f"Current: {friendly_label}"
                    )

            if hasattr(self, 'status_label') and self.status_label:
                self.status_label.config(text="Settings applied successfully!")
        else:
            messagebox.showerror("Error", f"Failed to apply setting: {setting.name}")

    def _create_slider_control(
        self, parent, setting, current_val, options, setting_id, callback=None
    ):
        """Create slider control for range-based settings"""
        control_frame = ttk.Frame(parent)
        control_frame.pack(fill=tk.X, pady=(0, 10))

        ttk.Label(control_frame, text="Adjust:", style="Description.TLabel").pack(
            side=tk.LEFT, padx=(0, 10)
        )

        # Determine slider range from setting.values when possible
        import re

        values_str = str(getattr(setting, "values", "") or "")
        m = re.search(r"\b(\d+)\s*.*?-.*?\s*(\d+)\b", values_str)
        if m:
            from_val = int(m.group(1))
            to_val = int(m.group(2))
        else:
            # Default ranges for specific settings
            setting_name_lower = str(setting.value_name).lower()
            setting_display_name_lower = str(setting.name).lower()

            if (
                "mousesensitivity" in setting_name_lower
                or "mouse sensitivity" in setting_display_name_lower
            ):
                from_val, to_val = 1, 20
            elif (
                "mousespeed" in setting_name_lower
                or "mouse speed" in setting_display_name_lower
            ):
                if "enhance pointer precision" in setting_display_name_lower:
                    from_val, to_val = 1, 20
                else:
                    from_val, to_val = 0, 2  # For basic mouse speed (Slow/Medium/Fast)
            elif (
                "doubleclickspeed" in setting_name_lower
                or "double-click speed" in setting_display_name_lower
            ):
                from_val, to_val = 200, 600  # Typical double-click speed range
            else:
                from_val, to_val = 0, 100

        # Create slider
        try:
            current_num = (
                float(current_val) if current_val is not None else float(from_val)
            )
        except (TypeError, ValueError):
            current_num = float(from_val)

        slider_var = tk.DoubleVar(value=current_num)

        # Current value label
        value_label = ttk.Label(
            control_frame,
            text=f"Current: {int(current_num)}",
            style="Description.TLabel",
        )
        value_label.pack(side=tk.LEFT, padx=(10, 5))

        # Update value label when slider moves
        def update_label(*args):
            value_label.config(text=f"Current: {int(slider_var.get())}")

        slider_var.trace("w", update_label)

        slider = ttk.Scale(
            control_frame,
            from_=from_val,
            to=to_val,
            variable=slider_var,
            orient=tk.HORIZONTAL,
            length=250,
        )

        # Add descriptive labels for specific settings
        setting_display_name_lower = str(setting.name).lower()
        if (
            from_val == 1
            and to_val == 20
            and (
                "mousesensitivity" in str(setting.value_name).lower()
                or "enhance pointer precision" in setting_display_name_lower
            )
        ):
            ttk.Label(
                control_frame, text="(Low ← → High)", style="Description.TLabel"
            ).pack(side=tk.LEFT, padx=(5, 0))
        elif (
            from_val == 0
            and to_val == 2
            and "mouse speed" in setting_display_name_lower
        ):
            ttk.Label(
                control_frame, text="(Slow ← → Fast)", style="Description.TLabel"
            ).pack(side=tk.LEFT, padx=(5, 0))
        elif "double-click speed" in setting_display_name_lower:
            ttk.Label(
                control_frame, text="(Slow ← → Fast)", style="Description.TLabel"
            ).pack(side=tk.LEFT, padx=(5, 0))
        elif "TaskbarAl" in str(setting.value_name):
            ttk.Label(
                control_frame, text="(Left ← → Center)", style="Description.TLabel"
            ).pack(side=tk.LEFT, padx=(5, 0))

        slider.pack(side=tk.LEFT, padx=(0, 10))

        if callback:
            slider.bind(
                "<ButtonRelease-1>",
                lambda e, s=setting, v=slider_var: callback(s, v.get()),
            )
        else:
            slider.bind(
                "<ButtonRelease-1>",
                lambda e, sid=setting_id, s=setting, v=slider_var: (
                    self._apply_slider_value(sid, s, v)
                ),
            )

        return slider_var

    def _parse_binary_setting_value(self, setting, current_val):
        """Parse REG_BINARY settings to extract meaningful values"""
        if not current_val:
            return None

        try:
            # Convert binary data to bytes if it's a string
            if isinstance(current_val, str):
                import binascii

                current_val = binascii.unhexlify(current_val.replace(" ", ""))

            # Taskbar position parsing (StuckRects3)
            if "StuckRects3" in setting.key_path:
                return self._parse_taskbar_binary(current_val)

            # Visual effects parsing (UserPreferencesMask)
            if "UserPreferencesMask" in str(setting.key_path):
                return self._parse_visual_effects_binary(current_val)

            # File Explorer view settings
            if "Explorer\\Streams" in setting.key_path:
                return self._parse_explorer_view_binary(current_val)

            # Start Menu layout
            if "CloudStore" in setting.key_path and "start.layout" in setting.key_path:
                return self._parse_start_menu_layout_binary(current_val)

            # Pinned taskbar apps
            if "Explorer\\Taskband" in setting.key_path:
                return self._parse_pinned_apps_binary(current_val, "taskbar")

            # Pinned Start Menu items
            if "Explorer\\StartPage2" in setting.key_path:
                return self._parse_pinned_apps_binary(current_val, "startmenu")

        except Exception:
            pass  # Return None if parsing fails

        return None

    def _parse_taskbar_binary(self, binary_data):
        """Parse taskbar binary data to extract position and auto-hide settings"""
        if len(binary_data) < 20:
            return None

        try:
            # Taskbar position is typically at offset 12 in the binary data
            # 0 = Bottom, 1 = Left, 2 = Top, 3 = Right
            position = binary_data[12] if len(binary_data) > 12 else 0
            position_map = {0: "Bottom", 1: "Left", 2: "Top", 3: "Right"}

            # Auto-hide is typically at offset 8
            # 0 = Auto-hide enabled, 2 = Auto-hide disabled
            auto_hide = binary_data[8] if len(binary_data) > 8 else 2
            auto_hide_map = {0: "Enable", 2: "Disable"}

            # Determine which setting this is based on the setting name
            setting_name = str(getattr(self, "_current_setting_name", "")).lower()

            if "location" in setting_name or "position" in setting_name:
                return position_map.get(position, "Bottom")
            elif "auto-hide" in setting_name or "autohide" in setting_name:
                return auto_hide_map.get(auto_hide, "Disable")

        except Exception:
            pass

        return None

    def _parse_visual_effects_binary(self, binary_data):
        """Parse visual effects binary data to extract animation settings"""
        if len(binary_data) < 8:
            return None

        try:
            # Visual effects are typically controlled by bits in the binary data
            # This is a simplified approach - actual bit positions may vary
            byte_3 = binary_data[3] if len(binary_data) > 3 else 0

            # Check specific bits for common visual effects
            animations_enabled = (byte_3 & 0x02) == 0  # Bit 1 controls animations
            controls_animated = (
                byte_3 & 0x04
            ) == 0  # Bit 2 controls control animations

            setting_name = str(getattr(self, "_current_setting_name", "")).lower()

            if "animation" in setting_name:
                return "Enable" if not animations_enabled else "Disable"
            elif "control" in setting_name:
                return "Enable" if not controls_animated else "Disable"

        except Exception:
            pass

        return None

    def _parse_explorer_view_binary(self, binary_data):
        """Parse File Explorer view settings binary data"""
        if len(binary_data) < 10:
            return None

        try:
            # This is a simplified parser for Explorer view settings
            # The actual structure is complex, so we'll provide a descriptive result
            return "Custom view settings"
        except Exception:
            pass

        return None

    def _parse_start_menu_layout_binary(self, binary_data):
        """Parse Start Menu layout binary data"""
        if len(binary_data) < 10:
            return None

        try:
            # Start Menu layout is complex - provide descriptive result
            return "Custom Start Menu layout"
        except Exception:
            pass

        return None

    def _parse_pinned_apps_binary(self, binary_data, app_type):
        """Parse pinned apps binary data for taskbar or Start Menu"""
        if len(binary_data) < 10:
            return None

        try:
            # Pinned apps data is complex - count approximate number of pinned items
            # This is a simplified approach
            if app_type == "taskbar":
                return "Pinned taskbar apps configured"
            else:
                return "Pinned Start Menu items configured"
        except Exception:
            pass

        return None

    def _parse_multi_sz_setting_value(self, setting, current_val):
        """Parse REG_MULTI_SZ settings like Virtual Memory Size"""
        if not current_val:
            return "Not configured"

        try:
            # Handle Virtual Memory Size specifically
            if "Virtual Memory" in setting.name or "PagingFiles" in setting.value_name:
                return self._parse_virtual_memory_config(current_val)

            # For other multi-string values, join them
            if isinstance(current_val, (list, tuple)):
                return ", ".join(str(v) for v in current_val if v)
            elif isinstance(current_val, str):
                # Split on null characters if it's a single string with multiple values
                parts = current_val.split("\x00")
                return ", ".join(part for part in parts if part.strip())

        except Exception:
            pass

        return str(current_val)

    def _parse_virtual_memory_config(self, current_val):
        """Parse virtual memory configuration from registry"""
        try:
            if isinstance(current_val, str):
                # Format: "C:\pagefile.sys 1024 4096"
                parts = current_val.split()
                if len(parts) >= 3:
                    path = parts[0]
                    initial_size = parts[1]
                    max_size = parts[2]

                    # Convert to MB if needed
                    try:
                        initial_mb = int(initial_size)
                        max_mb = int(max_size)

                        if initial_mb >= 1024:
                            initial_display = f"{initial_mb // 1024} GB"
                        else:
                            initial_display = f"{initial_mb} MB"

                        if max_mb >= 1024:
                            max_display = f"{max_mb // 1024} GB"
                        else:
                            max_display = f"{max_mb} MB"

                        return f"{initial_display} - {max_display}"
                    except ValueError:
                        return f"{initial_size} - {max_size}"

            elif isinstance(current_val, (list, tuple)):
                # Handle multiple pagefiles
                configs = []
                for config in current_val:
                    if config.strip():
                        parts = config.split()
                        if len(parts) >= 3:
                            path = parts[0]
                            initial_size = parts[1]
                            max_size = parts[2]
                            configs.append(f"{path}: {initial_size}-{max_size}")
                return "; ".join(configs) if configs else "Not configured"

        except Exception:
            pass

        return "Custom configuration"

    def _get_option_hint(self, setting, option_name):
        """Get hint text for a specific option"""
        if hasattr(setting, "option_hints") and setting.option_hints:
            return setting.option_hints.get(option_name, "")
        return ""

    def _get_friendly_label_for_value(self, setting, current_val):
        """Get user-friendly label for a current registry value"""
        if current_val is None:
            return "Unknown"

        # Handle REG_BINARY settings specially
        if setting.value_type == "REG_BINARY":
            # Check if this setting has option_hints (checkboxes)
            if hasattr(setting, "option_hints") and setting.option_hints:
                # Count how many options are enabled
                import re
                import binascii
                import struct

                enabled_count = 0
                total_count = 0

                try:
                    if isinstance(current_val, str):
                        hex_str = current_val.replace(" ", "")
                        binary_data = binascii.unhexlify(hex_str)
                    elif isinstance(current_val, (bytes, bytearray)):
                        binary_data = current_val
                    else:
                        binary_data = None

                    if binary_data:
                        padded = binary_data.ljust(4, b'\x00')
                        int_value = struct.unpack('<I', padded[:4])[0]

                        for option_name, description in setting.option_hints.items():
                            bit_match = re.search(r'Bit\s*(\d+)', description, re.IGNORECASE)
                            if bit_match:
                                bit_num = int(bit_match.group(1))
                                total_count += 1
                                if (int_value & (1 << bit_num)) != 0:
                                    enabled_count += 1

                        return f"{enabled_count} of {total_count} effects enabled"
                except Exception:
                    pass

            # Store setting name for binary parsing
            self._current_setting_name = setting.name
            parsed_value = self._parse_binary_setting_value(setting, current_val)
            if parsed_value:
                return parsed_value

        # Handle REG_MULTI_SZ settings specially (like Virtual Memory)
        if setting.value_type == "REG_MULTI_SZ":
            parsed_value = self._parse_multi_sz_setting_value(setting, current_val)
            if parsed_value:
                return parsed_value

        # Parse options to find the label for this value
        options = self._parse_setting_options(setting, current_val)
        for label, value in options.items():
            if str(current_val) == str(value):
                return label

        # If no friendly label found, return the raw value
        return str(current_val)

    def _resolve_system_settings_target(self, setting) -> str:
        """
        Resolve the best launch target for a setting.

        Returns:
            str: "uri:ms-settings:..." or "cmd:<command line>"
        """
        setting_name = (getattr(setting, "name", "") or "").strip()
        key_path = (getattr(setting, "key_path", "") or "").lower()
        value_name = (getattr(setting, "value_name", "") or "").lower()
        name_lower = setting_name.lower()

        # Exact overrides for settings that should always open specific pages/dialogs.
        exact_map: Dict[str, str] = {
            "Desktop Wallpaper": "uri:ms-settings:personalization-background",
            "Wallpaper Style (Stretch/Fill/Fit)": "uri:ms-settings:personalization-background",
            "Tile Wallpaper": "uri:ms-settings:personalization-background",
            "App Theme (Light/Dark)": "uri:ms-settings:personalization-colors",
            "System Theme (Light/Dark)": "uri:ms-settings:personalization-colors",
            "Accent Color": "uri:ms-settings:personalization-colors",
            "Accent Color (Auto-Selected)": "uri:ms-settings:personalization-colors",
            "Show Accent on Start/Taskbar": "uri:ms-settings:personalization-colors",
            "Taskbar Alignment": "uri:ms-settings:taskbar",
            "Taskbar Search Box": "uri:ms-settings:taskbar",
            "Start Menu - Show Suggestions": "uri:ms-settings:personalization-start",
            "Find My Device": "uri:ms-settings:findmydevice",
            "Game Mode": "uri:ms-settings:gaming-gamemode",
            "Game Bar - Enable": "uri:ms-settings:gaming-gamebar",
            "Captures - Record in Background": "uri:ms-settings:gaming-captures",
            "TruePlay (Anti-Cheat)": "uri:ms-settings:gaming-trueplay",
            "Time Zone": "uri:ms-settings:dateandtime",
        }
        if setting_name in exact_map:
            return exact_map[setting_name]

        # Path-driven routing for deterministic and maintainable mapping.
        if "\\control panel\\powercfg" in key_path:
            return "uri:ms-settings:powersleep"
        if "\\control\\power\\user\\powerschemes" in key_path:
            return "cmd:rundll32.exe shell32.dll,Control_RunDLL powercfg.cpl,,3"
        if "\\explorer\\bitbucket" in key_path:
            return "cmd:explorer.exe shell:RecycleBinFolder"
        if "\\explorer\\advanced" in key_path or "\\explorer\\streams" in key_path:
            return "cmd:rundll32.exe shell32.dll,Options_RunDLL 0"
        if (
            "\\control panel\\mouse" in key_path
            or "\\control panel\\cursors" in key_path
        ):
            return "cmd:control mouse"
        if "\\control panel\\keyboard" in key_path:
            return "cmd:control keyboard"
        if "\\precisiontouchpad" in key_path:
            return "uri:ms-settings:devices-touchpad"
        if "\\control panel\\international" in key_path:
            return "cmd:intl.cpl"
        if "\\timezoneinformation" in key_path:
            return "uri:ms-settings:dateandtime"
        if "\\narrator\\noroam" in key_path:
            return "uri:ms-settings:accessibility-narrator"
        if "\\screenmagnifier" in key_path:
            return "uri:ms-settings:accessibility-magnifier"
        if "\\accessibility\\highcontrast" in key_path:
            return "uri:ms-settings:accessibility-contrastthemes"
        if (
            "\\accessibility\\stickykeys" in key_path
            or "\\accessibility\\keyboard response" in key_path
            or "\\accessibility\\togglekeys" in key_path
        ):
            return "uri:ms-settings:accessibility-keyboard"
        if "\\accessibility\\mousekeys" in key_path:
            return "uri:ms-settings:accessibility-mouse"
        if (
            "\\accessibility\\caption" in key_path
            or "\\accessibility\\configuration" in key_path
        ):
            return "uri:ms-settings:accessibility-captions"
        if "\\capabilityaccessmanager\\consentstore\\webcam" in key_path:
            return "uri:ms-settings:privacy-webcam"
        if "\\capabilityaccessmanager\\consentstore\\microphone" in key_path:
            return "uri:ms-settings:privacy-microphone"
        if "\\capabilityaccessmanager\\consentstore\\location" in key_path:
            return "uri:ms-settings:privacy-location"
        if "\\capabilityaccessmanager\\consentstore\\contacts" in key_path:
            return "uri:ms-settings:privacy-contacts"
        if "\\capabilityaccessmanager\\consentstore\\appointments" in key_path:
            return "uri:ms-settings:privacy-calendar"
        if "\\capabilityaccessmanager\\consentstore\\documentslibrary" in key_path:
            return "uri:ms-settings:privacy-documents"
        if "\\capabilityaccessmanager\\consentstore\\pictureslibrary" in key_path:
            return "uri:ms-settings:privacy-pictures"
        if "\\capabilityaccessmanager\\consentstore\\videoslibrary" in key_path:
            return "uri:ms-settings:privacy-videos"
        if "\\memory management" in key_path or "\\prioritycontrol" in key_path:
            if value_name in {"pagingfiles", "disablepagingexecutive"}:
                return "cmd:sysdm.cpl"
            if value_name == "executeoptions":
                return "cmd:SystemPropertiesDataExecutionPrevention.exe"
            return "cmd:SystemPropertiesPerformance.exe"

        # Name hints for settings that share broad key paths.
        if "power" in name_lower and "plan" in name_lower:
            return "uri:ms-settings:powersleep"
        if (
            "hibernate" in name_lower
            or "wake timer" in name_lower
            or "lid close" in name_lower
        ):
            return "cmd:rundll32.exe shell32.dll,Control_RunDLL powercfg.cpl,,3"
        if "taskbar" in name_lower:
            return "uri:ms-settings:taskbar"
        if "start menu" in name_lower:
            return "uri:ms-settings:personalization-start"
        if "camera" in name_lower:
            return "uri:ms-settings:privacy-webcam"
        if "microphone" in name_lower:
            return "uri:ms-settings:privacy-microphone"
        if "location" in name_lower:
            return "uri:ms-settings:privacy-location"

        # Category fallback.
        category = getattr(setting, "category", None)
        category_map: Dict[SettingCategory, str] = {
            SettingCategory.APPEARANCE: "uri:ms-settings:personalization",
            SettingCategory.FILE_EXPLORER: "cmd:rundll32.exe shell32.dll,Options_RunDLL 0",
            SettingCategory.TASKBAR: "uri:ms-settings:taskbar",
            SettingCategory.POWER: "uri:ms-settings:powersleep",
            SettingCategory.PRIVACY: "uri:ms-settings:privacy",
            SettingCategory.KEYBOARD: "uri:ms-settings:mousetouchpad",
            SettingCategory.SYSTEM: "uri:ms-settings:system",
            SettingCategory.NETWORK: "uri:ms-settings:network",
        }
        return category_map.get(category, "uri:ms-settings:")

    def _launch_system_settings(self, setting):
        """Launch the best related Windows Settings/Control Panel location."""
        target = self._resolve_system_settings_target(setting)
        try:
            if target.startswith("uri:"):
                uri = target[4:]
                os.startfile(uri)
            elif target.startswith("cmd:"):
                cmd = target[4:]
                subprocess.Popen(cmd.split(), shell=False)
        except Exception:
            # Non-blocking UX: fail quietly so manual edits still work.
            pass

    def _create_system_settings_link(self, parent, setting):
        """Create a link button to open system settings for this setting"""
        import tkinter as tk
        from tkinter import ttk

        # Create a link-style button
        link_btn = ttk.Button(
            parent,
            text="Open Related Setting",
            command=lambda: self._launch_system_settings(setting),
            style="Link.TButton",
        )

        # Configure link style if not already done
        try:
            style = ttk.Style()
            style.configure(
                "Link.TButton",
                foreground="blue",
                font=("Segoe UI", 9, "underline"),
                relief="flat",
                background="white",
            )
        except:
            pass

        return link_btn

    def _should_show_system_settings_link(self, setting):
        """Determine if a setting should show system settings link"""
        # Show system settings link for ALL settings in Manual Configuration
        # This provides users with direct access to native Windows settings
        return True

    def _create_tooltip(self, widget, text):
        """Create a tooltip for a widget"""

        def on_enter(event):
            tooltip = tk.Toplevel()
            tooltip.wm_overrideredirect(True)
            tooltip.wm_geometry(f"+{event.x_root + 10}+{event.y_root + 10}")

            label = tk.Label(
                tooltip,
                text=text,
                background=self.surface_alt_color,
                foreground=self.fg_color,
                relief=tk.SOLID,
                borderwidth=1,
                font=("Segoe UI", 9),
            )
            label.pack()

            widget.tooltip = tooltip

        def on_leave(event):
            if hasattr(widget, "tooltip"):
                widget.tooltip.destroy()
                del widget.tooltip

        widget.bind("<Enter>", on_enter)
        widget.bind("<Leave>", on_leave)

    def _create_button_controls(
        self, parent, setting, current_val, options, setting_id, callback=None
    ):
        """Create button controls for multi-option settings"""
        control_frame = ttk.Frame(parent)
        control_frame.pack(fill=tk.X, pady=(0, 10))

        ttk.Label(control_frame, text="Select:", style="Description.TLabel").pack(
            side=tk.LEFT, padx=(0, 10)
        )

        buttons_frame = ttk.Frame(control_frame)
        buttons_frame.pack(side=tk.LEFT)

        buttons = []
        for option_name, option_value in options.items():
            # Compare current value with option value for selection state
            is_selected = str(current_val) == str(option_value)

            option_btn = ttk.Button(
                buttons_frame,
                text=option_name,
                style=("Accent.TButton" if is_selected else "TButton"),
                width=12,
            )
            option_btn.pack(side=tk.LEFT, padx=(0, 5))

            # Add tooltip if hint is available
            hint = self._get_option_hint(setting, option_name)
            if hint:
                self._create_tooltip(option_btn, hint)

            if callback:
                option_btn.bind(
                    "<Button-1>",
                    lambda e, s=setting, v=option_value, btn=option_btn: callback(
                        s, v, btn
                    ),
                )
            else:
                option_btn.bind(
                    "<Button-1>",
                    lambda e, sid=setting_id, s=setting, v=option_value: (
                        self._apply_setting_value(sid, s, v)
                    ),
                )
            buttons.append((option_btn, option_value))

        return buttons

    def _create_simple_controls(
        self, parent, setting, current_val, options, setting_id, callback=None
    ):
        """Create simple controls for basic settings"""
        control_frame = ttk.Frame(parent)
        control_frame.pack(fill=tk.X, pady=(0, 10))

        buttons = []
        for option_name, option_value in options.items():
            # Compare current value with option value for selection state
            is_selected = str(current_val) == str(option_value)

            option_btn = ttk.Button(
                control_frame,
                text=option_name,
                style=("Accent.TButton" if is_selected else "TButton"),
                width=15,
            )
            option_btn.pack(side=tk.LEFT, padx=(0, 8))

            # Add tooltip if hint is available
            hint = self._get_option_hint(setting, option_name)
            if hint:
                self._create_tooltip(option_btn, hint)

            if callback:
                option_btn.bind(
                    "<Button-1>",
                    lambda e, s=setting, v=option_value, btn=option_btn: callback(
                        s, v, btn
                    ),
                )
            else:
                option_btn.bind(
                    "<Button-1>",
                    lambda e, sid=setting_id, s=setting, v=option_value: (
                        self._apply_setting_value(sid, s, v)
                    ),
                )
            buttons.append((option_btn, option_value))

        return buttons

    def _create_text_control(
        self, parent, setting, current_val, options, setting_id, callback=None
    ):
        """Create simple text entry control for unbounded settings"""
        control_frame = ttk.Frame(parent)
        control_frame.pack(fill=tk.X, pady=(0, 10))

        ttk.Label(control_frame, text="Value:", style="Description.TLabel").pack(
            side=tk.LEFT, padx=(0, 10)
        )

        entry_var = tk.StringVar(
            value=str(current_val) if current_val is not None else ""
        )
        entry = ttk.Entry(control_frame, textvariable=entry_var, width=30)
        entry.pack(side=tk.LEFT, padx=(0, 10))

        def apply_action():
            if callback:
                callback(setting, entry_var.get())
            else:
                self._apply_setting_value(setting_id, setting, entry_var.get())

        apply_btn = ttk.Button(
            control_frame,
            text="Set" if callback else "Apply",
            command=apply_action,
            width=10,
        )
        apply_btn.pack(side=tk.LEFT)
        return []

    def _parse_setting_options(self, setting, current_val):
        """Parse setting options from values field or create default options"""
        options = {}

        # Check if setting has explicit options defined
        if hasattr(setting, "options") and setting.options:
            return setting.options

        # Parse from values field in settings.json
        if hasattr(setting, "values") and setting.values:
            # Check if values is already a dictionary (parsed by setting_loader)
            if isinstance(setting.values, dict):
                # setting_loader parses as: registry_value -> user_friendly_label
                # But we need: user_friendly_label -> registry_value for display
                for reg_val, label in setting.values.items():
                    options[label] = reg_val
                return options

            # Otherwise, parse from string format
            values_str = str(setting.values)

            # If it's a numeric range (e.g. "1-20"), it's a slider setting, not discrete options.
            import re

            if re.search(r"\b\d+\s*-\s*\d+\b", values_str):
                return {}

            # Split on common separators.
            # Example formats:
            # - "0 = Left, 1 = Center"
            # - "0 = Off; 1 = On"
            # - "0=Slow,1=Medium,2=Fast"
            parts_list = re.split(r"[,;]", values_str)
            for option in parts_list:
                if "=" not in option:
                    continue
                left, right = option.split("=", 1)
                value = left.strip()  # Registry value (e.g., "0", "1")
                name = right.strip()  # User-friendly label (e.g., "Left", "Center")
                if value and name:
                    options[name] = value  # Map label -> registry value
        else:
            # Default boolean options with user-friendly labels
            if setting.value_type == "REG_DWORD":
                options = {"Enable": "1", "Disable": "0"}
            elif setting.value_type == "REG_SZ":
                options = {"Enable": "1", "Disable": "0"}

        return options

    def _toggle_setting_expansion(self, setting_id):
        """Toggle expansion state of a setting"""
        if self.expanded_setting_id == setting_id:
            self._collapse_setting_row(setting_id)
            self.expanded_setting_id = None
            return

        if self.expanded_setting_id is not None:
            self._collapse_setting_row(self.expanded_setting_id)

        self.expanded_setting_id = setting_id
        self._expand_setting_row(setting_id)

    def _collapse_setting_row(self, setting_id):
        """Hide the options panel for a setting and update the triangle to ▶."""
        row = self.manual_row_widgets.get(setting_id)
        if not row:
            return
        row["triangle"].config(text="▶")
        row["options_frame"].pack_forget()

    def _expand_setting_row(self, setting_id):
        """Show the options panel for a setting and update the triangle to ▼."""
        row = self.manual_row_widgets.get(setting_id)
        if not row:
            return
        row["triangle"].config(text="▼")
        row["options_frame"].pack(fill=tk.X, pady=(12, 0), padx=(25, 0))

    def _apply_and_log_change(self, setting, new_value):
        """Apply a setting change: write to Registry, log to history, and flag restart if needed.

        Steps:
        1. Read the current registry value (for history logging).
        2. Convert new_value to the correct Python type for the registry type.
        3. Write the value via RegistryHandler.
        4. On success, log the change to HistoryManager and mark restart_pending
           if the setting requires it.
        5. On failure, show an error dialog.

        Args:
            setting: The RegistrySetting being modified.
            new_value: The new value to write (may be str, int, etc.).

        Returns:
            True if the write succeeded, False otherwise.
        """
        old_value = self.registry_handler.read_value(
            setting.hive, setting.key_path, setting.value_name
        )

        # Convert new_value to the correct type for the registry
        if setting.value_type == "REG_SZ":
            final_val = str(new_value)
        elif setting.value_type == "REG_DWORD":
            final_val = int(new_value)
        else:
            final_val = new_value

        success = self.registry_handler.write_value(
            setting.hive,
            setting.key_path,
            setting.value_name,
            setting.value_type,
            final_val,
        )

        if success:
            # Update cache to reflect the change
            self.registry_cache[(setting.hive, setting.key_path, setting.value_name)] = final_val
            self.history_manager.log_change(setting, old_value, final_val)
            if getattr(setting, "requires_restart", False):
                self.restart_pending = True
            self.update_status(f"Updated: {setting.name}")
        else:
            messagebox.showerror("Error", f"Failed to update {setting.name}")

        return success

    def _apply_slider_value(self, setting_id, setting, var):
        """Apply a slider value to a setting and refresh the row's visual state.

        Called when the user releases the mouse button on a slider control.
        Rounds the float value to the nearest integer before applying.
        """
        new_val_num = int(round(var.get()))
        success = self._apply_and_log_change(setting, new_val_num)
        if success:
            self._update_row_selection_state(setting_id)

    def _apply_setting_value(self, setting_id, setting, value):
        """Apply a button/text value to a setting and refresh the row's visual state.

        Called by button controls (Enable/Disable, multi-option) and text entry.
        """
        success = self._apply_and_log_change(setting, value)
        if success:
            self._update_row_selection_state(setting_id)

    def _update_row_selection_state(self, setting_id):
        """Refresh the visual state of a setting row after a value change.

        Re-reads the registry value and updates:
        - The "Current: ..." label with a user-friendly description.
        - Button styles (Accent.TButton for the selected option).
        - Slider position (if a slider control exists).
        """
        row = self.manual_row_widgets.get(setting_id)
        if not row:
            return

        setting = row.get("setting")
        if not setting:
            return

        # Read current registry value from cache (updated by _apply_and_log_change)
        current_val = self._get_cached_registry_value(setting)

        # Update current value display
        friendly_label = self._get_friendly_label_for_value(setting, current_val)
        current_value_label = row.get("current_value_label")
        if current_value_label:
            current_value_label.config(text=f"Current: {friendly_label}")

        # Update button selection states
        buttons = row.get("buttons", [])
        if buttons:
            for btn, opt_val in buttons:
                # Compare registry value with option value
                is_selected = str(current_val) == str(opt_val)
                btn.configure(style=("Accent.TButton" if is_selected else "TButton"))

        # Update slider value if present
        slider_var = row.get("slider_var")
        if slider_var and current_val is not None:
            try:
                slider_var.set(float(current_val))
            except (TypeError, ValueError):
                pass  # Keep current slider value if conversion fails

    def update_status(self, text, progress=None):
        """Update the status bar text and optionally show a progress bar.

        Args:
            text: Status message to display (e.g. "Applying settings...").
            progress: Optional float 0.0-1.0 representing completion percentage.
                      When provided, the progress bar is shown and updated.
                      When None, the progress bar is hidden.
        """
        if not self.status_label:
            return

        self.status_label.config(text=text)
        if progress is not None:
            if self.progress_bar:
                self.progress_bar.pack(side=tk.RIGHT, padx=15, pady=8)
                self.progress_bar.config(value=progress * 100)
        else:
            if self.progress_bar:
                self.progress_bar.pack_forget()
        self.root.update_idletasks()

    def run_async(self, func, *args, **kwargs):
        """Execute a function in a background thread to keep the UI responsive.

        Sets is_busy=True to prevent concurrent operations.  When the task
        completes, resets is_busy, updates the status to "Ready", and
        prompts for a restart if any applied setting requires it.

        Args:
            func: The callable to execute in the background.
            *args, **kwargs: Arguments forwarded to func.
        """
        if self.is_busy:
            return  # Prevent concurrent operations
        self.is_busy = True

        def wrapper():
            try:
                func(*args, **kwargs)
            finally:
                self.is_busy = False
                self.update_status("Ready")
                if self.restart_pending:
                    self.root.after(100, self._prompt_for_restart)
                    self.restart_pending = False

        threading.Thread(target=wrapper, daemon=True).start()

    def _apply_settings_list(self, settings_list: List[Setting], profile_name: str):
        """Apply a list of setting objects to the system with restore point backup.

        Creates a temporary Profile from the list, checks for restart requirements,
        creates a system restore point, and applies all settings in safe_mode=False
        (including those that require a restart).

        Args:
            settings_list: List of Setting objects to apply.
            profile_name: Human-readable name for the restore point and status messages.
        """
        from src.models.profile import Profile

        # Build a temporary profile from the settings list
        temp_profile = Profile(name=profile_name)
        temp_profile.settings = {s.id: s for s in settings_list}

        # Check for restart requirement
        for setting in temp_profile.settings.values():
            if getattr(setting, "requires_restart", False):
                self.restart_pending = True
                break

        def task():
            self.update_status("Creating Restore Point...", 0.2)
            self.backup_manager.create_restore_point(
                f"WinSet Before Apply: {profile_name}"
            )
            self.update_status("Applying custom settings...", 0.5)

            results = temp_profile.apply_all(safe_mode=False)

            self.update_status("Apply Complete", 1.0)
            messagebox.showinfo(
                "Success", f"Applied {sum(1 for v in results.values() if v)} settings."
            )

        self.run_async(task)

    def _save_settings_list_to_file(self, settings_list: List[Setting]):
        """Show a save dialog and export a list of settings to a JSON file.

        Used by the preset creation wizard to save user-configured settings
        as a reusable .json preset file.

        Args:
            settings_list: List of Setting objects with their values already set.
        """
        file_path = filedialog.asksaveasfilename(
            defaultextension=".json",
            filetypes=[("JSON files", "*.json")],
            title="Save Custom Preset",
            initialdir=os.path.join(os.getcwd(), "presets"),
        )
        if not file_path:
            return
        name = os.path.basename(file_path).replace(".json", "")
        if self.exporter.export_profile(settings_list, file_path, name):
            messagebox.showinfo("Success", "Preset saved successfully!")
        else:
            messagebox.showerror("Error", "Failed to save preset.")

    def _prompt_for_restart(self):
        """Show a dialog recommending a system restart after settings that require one.

        If the user accepts, triggers an immediate restart via `shutdown /r /t 1`.
        If the restart command fails, shows an error with manual restart instructions.
        """
        msg = "Some of the applied settings require a system restart to take full effect. Would you like to restart now?"
        if messagebox.askyesno("Restart Recommended", msg):
            try:
                subprocess.run(["shutdown", "/r", "/t", "1"], check=True)
            except Exception as e:
                messagebox.showerror(
                    "Restart Failed",
                    f"Could not restart the system automatically.\nPlease restart manually.\n\nError: {e}",
                )

    def export_settings(self):
        """Export all current system settings to a JSON profile file.

        Reads every setting from settings.json, queries the current registry
        value for each, and writes them to a user-chosen file via ProfileExporter.
        Runs in a background thread to keep the UI responsive.
        """
        try:
            file_path = filedialog.asksaveasfilename(
                defaultextension=".json", filetypes=[("JSON files", "*.json")]
            )
            if not file_path:
                return

            def task():
                self.update_status("Preparing export...", 0.1)
                settings = []
                all_cats = self.setting_loader.get_categories()

                for i, cat in enumerate(all_cats):
                    self.update_status(
                        f"Reading {cat.value}...", 0.1 + (0.7 * (i / len(all_cats)))
                    )
                    category_settings = self.setting_loader.get_settings_for_category(
                        cat
                    )

                    for s in category_settings:
                        val = self.registry_handler.read_value(
                            s.hive, s.key_path, s.value_name
                        )
                        if val is not None:
                            s.value = val
                            settings.append(s)

                self.update_status("Saving...", 0.9)
                if self.exporter.export_profile(settings, file_path, "WinSet Export"):
                    self.update_status("Export Complete", 1.0)
                    messagebox.showinfo(
                        "Success", f"Profile saved to {os.path.basename(file_path)}"
                    )
                else:
                    messagebox.showerror("Export Failed", "Failed to export settings")

        except Exception as e:
            import traceback

            traceback.print_exc()
            messagebox.showerror("Export Error", f"Error exporting settings: {str(e)}")

        self.run_async(task)

    def create_custom_preset(self):
        """Launch the two-step wizard to create a custom preset.

        Step 1 (_show_preset_selection_step): Let the user choose which settings
        to include from all available categories.
        Step 2 (_show_preset_configuration_step): Let the user set desired values
        for each selected setting, then save to file or apply immediately.
        """
        self._show_preset_selection_step()

    def _show_preset_selection_step(self):
        """Step 1 of the preset wizard: select settings to include.

        Displays a scrollable list of checkboxes grouped by category.
        The user selects one or more settings and clicks "Next" to proceed
        to the configuration step.
        """
        dialog = tk.Toplevel(self.root)
        dialog.title("Create Preset - Step 1: Select Settings")
        dialog.geometry("700x700")
        dialog.configure(bg=self.bg_color)
        dialog.transient(self.root)
        dialog.grab_set()
        self.center_dialog(dialog)

        # Header
        header = ttk.Frame(dialog, padding=20)
        header.pack(fill=tk.X)
        ttk.Label(header, text="Select Settings", style="Header.TLabel").pack(
            anchor="w"
        )
        ttk.Label(
            header,
            text="Choose which settings you want to include in your custom preset.",
            style="Description.TLabel",
        ).pack(anchor="w")

        # Content
        content = ttk.Frame(dialog)
        content.pack(fill=tk.BOTH, expand=True, padx=20)

        canvas = tk.Canvas(content, highlightthickness=0, bg=self.bg_color)
        scrollbar = ttk.Scrollbar(content, orient="vertical", command=canvas.yview)
        scrollable = ttk.Frame(canvas)

        canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)
        canvas.configure(yscrollcommand=scrollbar.set)

        window_id = canvas.create_window((0, 0), window=scrollable, anchor="nw")

        scrollable.bind(
            "<Configure>", lambda e: canvas.configure(scrollregion=canvas.bbox("all"))
        )
        canvas.bind(
            "<Configure>", lambda e: canvas.itemconfigure(window_id, width=e.width)
        )

        # Bind mousewheel for scrolling
        def _on_wheel(event):
            canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

        canvas.bind("<MouseWheel>", _on_wheel)
        scrollable.bind("<MouseWheel>", _on_wheel)
        dialog.bind("<MouseWheel>", _on_wheel)

        # Populate settings
        vars_map = {}  # setting_id -> (BooleanVar, SettingObject)

        for category in self.setting_loader.get_categories():
            settings = self.setting_loader.get_settings_for_category(category)
            if not settings:
                continue

            cat_frame = ttk.Frame(scrollable)
            cat_frame.pack(fill=tk.X, pady=(15, 5))
            ttk.Label(
                cat_frame,
                text=category.value.replace("_", " ").title(),
                style="Bold.TLabel",
            ).pack(anchor="w")

            for s in settings:
                row = ttk.Frame(scrollable)
                row.pack(fill=tk.X, padx=10, pady=2)
                var = tk.BooleanVar(value=False)
                vars_map[s.id] = (var, s)
                # Ensure Checkbutton matches the dark theme
                cb = ttk.Checkbutton(row, text=s.name, variable=var)
                cb.pack(anchor="w")

        # Footer
        footer = ttk.Frame(dialog, padding=20)
        footer.pack(fill=tk.X)

        def next_step():
            selected = [s for var, s in vars_map.values() if var.get()]
            if not selected:
                messagebox.showwarning(
                    "Selection Required",
                    "Please select at least one setting.",
                    parent=dialog,
                )
                return
            dialog.destroy()
            self._show_preset_configuration_step(selected)

        ttk.Button(footer, text="Cancel", command=dialog.destroy).pack(
            side=tk.RIGHT, padx=5
        )
        ttk.Button(
            footer, text="Next >", style="Accent.TButton", command=next_step
        ).pack(side=tk.RIGHT, padx=5)

    def _show_preset_configuration_step(self, selected_settings):
        """Step 2: Configure values for selected settings"""
        dialog = tk.Toplevel(self.root)
        dialog.title("Create Preset - Step 2: Configure Values")
        dialog.geometry("800x700")
        dialog.configure(bg=self.bg_color)
        dialog.transient(self.root)
        dialog.grab_set()
        self.center_dialog(dialog)

        # Header
        header = ttk.Frame(dialog, padding=20)
        header.pack(fill=tk.X)
        ttk.Label(header, text="Configure Values", style="Header.TLabel").pack(
            anchor="w"
        )
        ttk.Label(
            header,
            text="Set the desired values for your preset.",
            style="Description.TLabel",
        ).pack(anchor="w")

        # Content
        content = ttk.Frame(dialog)
        content.pack(fill=tk.BOTH, expand=True, padx=20)

        canvas = tk.Canvas(content, highlightthickness=0, bg=self.bg_color)
        scrollbar = ttk.Scrollbar(content, orient="vertical", command=canvas.yview)
        scrollable = ttk.Frame(canvas)

        canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)
        canvas.configure(yscrollcommand=scrollbar.set)
        window_id = canvas.create_window((0, 0), window=scrollable, anchor="nw")

        scrollable.bind(
            "<Configure>", lambda e: canvas.configure(scrollregion=canvas.bbox("all"))
        )
        canvas.bind(
            "<Configure>", lambda e: canvas.itemconfigure(window_id, width=e.width)
        )

        # Bind mousewheel for scrolling
        def _on_wheel(event):
            canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

        canvas.bind("<MouseWheel>", _on_wheel)
        scrollable.bind("<MouseWheel>", _on_wheel)
        dialog.bind("<MouseWheel>", _on_wheel)

        # State tracking
        preset_values = {}  # setting_id -> value

        # Populate rows
        for setting in selected_settings:
            # Read current value as default
            current_val = self.registry_handler.read_value(
                setting.hive, setting.key_path, setting.value_name
            )
            if current_val is not None:
                if isinstance(current_val, bytes):
                    current_val = current_val.decode("utf-8", errors="replace")
                preset_values[setting.id] = current_val

            # Create Row
            row_frame = ttk.LabelFrame(scrollable, text=setting.name, padding=10)
            row_frame.pack(fill=tk.X, pady=8)

            options = self._parse_setting_options(setting, current_val)

            setting.is_preset_editor = True  # Helper flag for text button label

            # Define update callback
            def update_value(s, v, btn=None):
                # Type conversion
                if s.value_type == "REG_SZ":
                    final_v = str(v)
                elif s.value_type == "REG_DWORD":
                    final_v = int(float(v))
                else:
                    final_v = v

                preset_values[s.id] = final_v

                # Visual feedback for buttons
                if btn:
                    for child in btn.master.winfo_children():
                        if isinstance(child, ttk.Button):
                            child.configure(style="TButton")
                    btn.configure(style="Accent.TButton")

            # Reuse control creation logic with callback
            if self._should_use_slider(setting, options):
                self._create_slider_control(
                    row_frame,
                    setting,
                    current_val,
                    options,
                    setting.id,
                    callback=update_value,
                )
            elif self._should_use_text_entry(setting, options):
                self._create_text_control(
                    row_frame,
                    setting,
                    current_val,
                    options,
                    setting.id,
                    callback=update_value,
                )
            elif len(options) > 2:
                self._create_button_controls(
                    row_frame,
                    setting,
                    current_val,
                    options,
                    setting.id,
                    callback=update_value,
                )
            else:
                self._create_simple_controls(
                    row_frame,
                    setting,
                    current_val,
                    options,
                    setting.id,
                    callback=update_value,
                )

        # Footer
        footer = ttk.Frame(dialog, padding=20)
        footer.pack(fill=tk.X)

        def get_final_settings() -> List[Setting]:
            final_settings = []
            for s in selected_settings:
                if s.id in preset_values:
                    s_copy = copy.deepcopy(s)
                    s_copy.value = preset_values[s.id]
                    final_settings.append(s_copy)
            return final_settings

        def save_to_file():
            final_settings = get_final_settings()
            if not final_settings:
                messagebox.showwarning(
                    "No Values Configured",
                    "Cannot save an empty preset.",
                    parent=dialog,
                )
                return
            dialog.destroy()
            self._save_settings_list_to_file(final_settings)

        def apply_settings():
            final_settings = get_final_settings()
            if not final_settings:
                messagebox.showwarning(
                    "No Values Configured",
                    "Cannot apply an empty preset.",
                    parent=dialog,
                )
                return
            dialog.destroy()
            self._apply_settings_list(final_settings, "Custom Preset")
            if messagebox.askyesno(
                "Save Preset?",
                "Settings applied. Would you also like to save these settings as a preset file for later use?",
            ):
                self._save_settings_list_to_file(final_settings)

        ttk.Button(
            footer,
            text="Back",
            command=lambda: [dialog.destroy(), self._show_preset_selection_step()],
        ).pack(side=tk.LEFT)
        ttk.Button(footer, text="Cancel", command=dialog.destroy).pack(
            side=tk.RIGHT, padx=5
        )
        ttk.Button(footer, text="💾 Save to File...", command=save_to_file).pack(
            side=tk.RIGHT, padx=5
        )
        ttk.Button(
            footer,
            text="✅ Apply Settings",
            style="Accent.TButton",
            command=apply_settings,
        ).pack(side=tk.RIGHT, padx=5)

    def center_dialog(self, dialog):
        """Centre a Toplevel dialog over the main application window.

        Forces Tk to compute the dialog's actual size before calculating
        the offset so the dialog is perfectly centred.
        """
        dialog.update_idletasks()
        x = (
            self.root.winfo_x()
            + (self.root.winfo_width() // 2)
            - (dialog.winfo_width() // 2)
        )
        y = (
            self.root.winfo_y()
            + (self.root.winfo_height() // 2)
            - (dialog.winfo_height() // 2)
        )
        dialog.geometry(f"+{x}+{y}")

    def import_settings(self):
        """Import settings from a previously exported JSON profile file.

        Opens a file picker, loads the profile via ProfileImporter, and
        shows a selection dialog so the user can choose which settings
        to apply from the profile.
        """
        file_path = filedialog.askopenfilename(filetypes=[("JSON files", "*.json")])
        if not file_path:
            return

        success, msg, profile = self.importer.load_profile(file_path)
        if not success:
            messagebox.showerror("Import Error", msg)
            return

        self._show_import_selection_dialog(profile)

    def _show_import_selection_dialog(self, profile):
        """Show a dialog to select specific settings from an imported profile.

        Displays all settings from the profile grouped by category, each
        with a checkbox (checked by default).  The user can select/deselect
        individual settings or toggle all, then click "Confirm" to apply
        the selected settings with a system restore point backup.

        Args:
            profile: A Profile object loaded by ProfileImporter.
        """
        dialog = tk.Toplevel(self.root)
        dialog.title(f"Import: {profile.name}")
        dialog.geometry("600x600")
        dialog.transient(self.root)
        dialog.grab_set()

        # Center dialog
        self.root.update_idletasks()
        x = self.root.winfo_x() + (self.root.winfo_width() // 2) - 300
        y = self.root.winfo_y() + (self.root.winfo_height() // 2) - 300
        dialog.geometry(f"+{x}+{y}")
        dialog.configure(bg=self.bg_color)

        # Header
        header = ttk.Frame(dialog, padding=15)
        header.pack(fill=tk.X)
        ttk.Label(header, text="Select Settings to Import", style="Header.TLabel").pack(
            anchor="w"
        )
        ttk.Label(
            header, text=f"Profile: {profile.name}", style="Description.TLabel"
        ).pack(anchor="w")

        # Content
        content = ttk.Frame(dialog, padding=15)
        content.pack(fill=tk.BOTH, expand=True)

        # List/Tree
        tree_frame = ttk.Frame(content)
        tree_frame.pack(fill=tk.BOTH, expand=True)

        tree_scroll = ttk.Scrollbar(tree_frame)
        tree_scroll.pack(side=tk.RIGHT, fill=tk.Y)

        # Use a canvas for the list to allow custom styling
        canvas = tk.Canvas(tree_frame, highlightthickness=0, bg=self.bg_color)
        scrollable = ttk.Frame(canvas)

        canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        tree_scroll.config(command=canvas.yview)
        canvas.config(yscrollcommand=tree_scroll.set)

        window_id = canvas.create_window((0, 0), window=scrollable, anchor="nw")

        def configure_scroll(event):
            canvas.configure(scrollregion=canvas.bbox("all"))
            canvas.itemconfigure(window_id, width=event.width)

        scrollable.bind("<Configure>", configure_scroll)
        canvas.bind(
            "<Configure>", lambda e: canvas.itemconfigure(window_id, width=e.width)
        )

        # Bind mousewheel
        def _on_wheel(event):
            canvas.yview_scroll(int(-1 * (event.delta / 120)), "units")

        canvas.bind("<MouseWheel>", _on_wheel)
        scrollable.bind("<MouseWheel>", _on_wheel)
        dialog.bind("<MouseWheel>", _on_wheel)

        # Populate settings grouped by category
        vars_map = {}
        settings_by_cat = {}
        for s in profile.settings.values():
            # Handle category whether it's an object/enum or string
            cat = getattr(s, "category", "General")
            if hasattr(cat, "value"):
                cat = cat.value
            cat_str = str(cat)

            if cat_str not in settings_by_cat:
                settings_by_cat[cat_str] = []
            settings_by_cat[cat_str].append(s)

        for cat, settings in settings_by_cat.items():
            cat_frame = ttk.Frame(scrollable)
            cat_frame.pack(fill=tk.X, pady=(10, 0))
            ttk.Label(
                cat_frame, text=cat.replace("_", " ").title(), style="Bold.TLabel"
            ).pack(anchor="w", padx=5)

            for s in settings:
                row = ttk.Frame(scrollable)
                row.pack(fill=tk.X, padx=15, pady=2)
                var = tk.BooleanVar(value=True)
                vars_map[s.id] = (var, s)
                ttk.Checkbutton(row, text=s.name, variable=var).pack(anchor="w")

        # Footer
        footer = ttk.Frame(dialog, padding=15)
        footer.pack(fill=tk.X)

        def apply():
            selected_settings = []
            for sid, (var, s) in vars_map.items():
                if var.get():
                    selected_settings.append(s)

            if not selected_settings:
                messagebox.showwarning("Warning", "No settings selected.")
                return

            dialog.destroy()

            # Apply only selected settings
            profile.settings = {s.id: s for s in selected_settings}

            if messagebox.askyesno(
                "Confirm",
                f"Apply {len(selected_settings)} settings from '{profile.name}'?",
            ):

                def task():
                    self.update_status("Creating Restore Point...", 0.2)
                    self.backup_manager.create_restore_point(
                        f"WinSet Import: {profile.name}"
                    )
                    self.update_status("Applying...", 0.5)
                    results = self.importer.apply_profile(profile, safe_mode=False)
                    self.update_status("Import Complete", 1.0)
                    messagebox.showinfo(
                        "Success",
                        f"Applied {sum(1 for v in results.values() if v)} settings.",
                    )

                self.run_async(task)

        ttk.Button(footer, text="Cancel", command=dialog.destroy).pack(
            side=tk.RIGHT, padx=5
        )
        ttk.Button(footer, text="Confirm", style="Accent.TButton", command=apply).pack(
            side=tk.RIGHT, padx=5
        )

        def toggle_all(state):
            for var, _ in vars_map.values():
                var.set(state)

        ttk.Button(footer, text="Select All", command=lambda: toggle_all(True)).pack(
            side=tk.LEFT, padx=5
        )
        ttk.Button(footer, text="Deselect All", command=lambda: toggle_all(False)).pack(
            side=tk.LEFT, padx=5
        )

    def apply_preset(self, preset_id):
        """Apply a built-in or custom preset after user confirmation.

        Shows a confirmation dialog explaining that presets act as overlays
        (only modifying the settings they contain).  If confirmed, creates
        a system restore point, then applies the preset in a background thread.

        Args:
            preset_id: The unique identifier of the preset (e.g. "gaming").
        """
        msg = (
            f"Are you sure you want to apply the '{preset_id.replace('_', ' ').title()}' preset?\n\n"
            "Applying a preset acts as an overlay: it only modifies the specific settings defined "
            "in the preset, leaving your other configurations unchanged.\n\n"
            "You can combine multiple presets by applying them one after another. "
            "If settings overlap, the most recently applied preset takes precedence."
        )

        if messagebox.askyesno("Confirm Preset Application", msg):
            # Check if any setting in the preset requires a restart
            _, _, profile = self.preset_manager.load_preset(preset_id)
            if profile:
                for setting in profile.settings:
                    if getattr(setting, "requires_restart", False):
                        self.restart_pending = True
                        break

            def task():
                self.update_status("Creating Restore Point...", 0.1)
                self.backup_manager.create_restore_point(
                    f"WinSet Before Preset: {preset_id}"
                )
                self.update_status(f"Applying {preset_id}...", 0.4)
                success, msg, results = self.preset_manager.apply_preset(preset_id)
                if success:
                    self.update_status("Preset Applied", 1.0)
                    messagebox.showinfo(
                        "Success",
                        f"Applied {sum(1 for v in results.values() if v)} settings.",
                    )
                else:
                    messagebox.showerror("Error", msg)

            self.run_async(task)

    def create_restore_point(self):
        """Create a manual system restore point via BackupManager.

        Runs in a background thread and shows a success/error dialog when complete.
        """

        def task():
            self.update_status("Creating Restore Point...", 0.5)
            success = self.backup_manager.create_restore_point(
                "WinSet Manual Restore Point"
            )
            if success:
                self.update_status("Restore Point Created", 1.0)
                messagebox.showinfo(
                    "Success", "System restore point created successfully."
                )
            else:
                messagebox.showerror("Error", "Failed to create restore point.")

        self.run_async(task)

    def open_system_tool(self, tool_name):
        """Launch a Windows system tool or Control Panel applet by name.

        Used by the Home tab buttons to open tools like control.exe,
        services.msc, msconfig.exe, taskmgr, etc.

        Args:
            tool_name: The executable or command to launch (e.g. "control", "services.msc").
        """
        try:
            os.startfile(tool_name)
            self.update_status(f"Opened {tool_name}")
        except Exception:
            messagebox.showerror("Error", "Failed to open system tool")
