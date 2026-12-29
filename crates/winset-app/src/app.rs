//! Application state, shell (header/tabs/status), theme handling,
//! background-task plumbing, and the Home tab.

use crate::data;
use crate::history::HistoryStore;
use crate::winget::{self, WingetPackage};
use eframe::egui::{Button, Context, Key, KeyboardShortcut, Modifiers, Ui, ViewportCommand};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use winset_core::platform::RegistryBackend;
use winset_core::preset::Preset;
use winset_core::profile::{Profile, ProfileSetting};
use winset_core::settings::{load_settings, Hive, RegistryValue, Setting};
use winset_core::{CoreError, CoreResult};
use winset_windows::powershell::PowerShellRunner;
use winset_windows::registry::WindowsRegistry;

pub(crate) const BUSY_TOOLTIP: &str = "A background task is running. Wait for it to finish.";
pub(crate) const BUSY_STATUS: &str = "A background task is running. Wait for it to finish.";
pub(crate) const EXIT_BUSY_STATUS: &str =
    "Cannot exit while a background task is running. Wait for it to finish.";

/// Home → System Tools launchers (label, executable, arguments).
pub const SYSTEM_TOOLS: &[(&str, &str, &[&str])] = &[
    ("Control Panel", "control.exe", &[]),
    ("Services", "mmc.exe", &["services.msc"]),
    ("MSConfig", "msconfig.exe", &[]),
    ("Task Manager", "taskmgr.exe", &[]),
    ("Programs & Features", "control.exe", &["appwiz.cpl"]),
    ("Network Settings", "control.exe", &["ncpa.cpl"]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Presets,
    Manual,
    Apps,
    History,
}

pub enum TaskMsg {
    Progress(String),
    Done(String),
}

/// One resolved target for a batch apply (preset/profile/wizard).
#[derive(Clone)]
pub struct ApplyTarget {
    pub id: String,
    pub name: String,
    pub hive: winset_core::settings::Hive,
    pub key_path: String,
    pub value_name: String,
    pub value_type: winset_core::settings::RegistryValueType,
    pub value: RegistryValue,
}

pub struct ProfileImportState {
    pub path: PathBuf,
    pub profile: Profile,
    pub selected: HashSet<String>,
}

pub struct WingetImportPending {
    pub path: PathBuf,
    pub packages: Vec<WingetPackage>,
    pub selected: HashSet<usize>,
}

pub struct WizardState {
    pub name: String,
    pub step2: bool,
    pub selected: HashSet<usize>,
    pub values: HashMap<usize, String>,
}

pub struct WinSetApp {
    pub dark: bool,
    pub tab: Tab,
    pub status: String,
    pub busy: bool,
    pub task_rx: Option<Receiver<TaskMsg>>,

    pub settings: Vec<Setting>,
    pub current: HashMap<usize, Option<RegistryValue>>,
    pub search: String,
    pub expanded: HashSet<usize>,
    pub edit_text: HashMap<usize, String>,
    pub choice: HashMap<usize, String>,
    pub numeric: HashMap<usize, f64>,
    /// Rows whose editor the user has actually changed since the last
    /// refresh. Absent rows only stay unapplied while untouched.
    pub edited: HashSet<usize>,

    pub builtin_presets: Vec<(String, Preset)>,
    pub user_presets: Vec<(String, Preset)>,
    /// Preset cards currently under the pointer (accent border).
    pub hovered_cards: HashSet<String>,
    pub wizard: Option<WizardState>,

    pub history_rows: Vec<crate::history::HistoryRow>,
    pub selected_history: Option<i64>,
    /// Change awaiting revert confirmation.
    pub pending_revert: Option<i64>,

    pub winget_exe: Option<PathBuf>,
    pub winget_include_versions: bool,
    pub winget_use_pinned: bool,
    pub winget_pending: Option<WingetImportPending>,

    pub profile_import: Option<ProfileImportState>,

    /// Ctrl+F / View → Focus Search requests focus for the sidebar box
    /// on the next frame it is rendered.
    pub focus_search: bool,
    pub show_shortcuts: bool,
    pub show_about: bool,
}

pub fn hex_color(hex: &str) -> eframe::egui::Color32 {
    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0);
    eframe::egui::Color32::from_rgb(r, g, b)
}

pub fn palette(dark: bool, key: &str) -> eframe::egui::Color32 {
    let themes = winset_core::theme::themes();
    let theme = if dark {
        &themes["dark"]
    } else {
        &themes["light"]
    };
    hex_color(theme[key])
}

pub fn apply_visuals(ctx: &eframe::egui::Context, dark: bool) {
    let mut visuals = if dark {
        eframe::egui::Visuals::dark()
    } else {
        eframe::egui::Visuals::light()
    };
    visuals.panel_fill = palette(dark, "bg");
    visuals.window_fill = palette(dark, "surface");
    visuals.override_text_color = Some(palette(dark, "fg"));
    visuals.selection.stroke.color = palette(dark, "accent");
    visuals.hyperlink_color = palette(dark, "accent");
    // Fluent-style subtle fills: default buttons are raised surfaces;
    // pressed/selected states use a quiet gray tint, never accent.
    // NOTE: active.fg_stroke also drives strong-text color in egui,
    // so it must stay the theme foreground in both modes.
    let tint = lerp_color(
        palette(dark, "bg"),
        palette(dark, "fg"),
        if dark { 0.10 } else { 0.07 },
    );
    visuals.selection.bg_fill = tint;
    visuals.widgets.active.bg_fill = tint;
    visuals.widgets.active.fg_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "fg"));
    visuals.widgets.inactive.bg_fill = palette(dark, "button_bg");
    visuals.widgets.hovered.bg_fill =
        lerp_color(palette(dark, "button_bg"), palette(dark, "fg"), 0.06);
    // Sleeker surfaces: lifted text fields, subtle borders, rounder corners.
    visuals.extreme_bg_color = palette(dark, "field_bg");
    visuals.faint_bg_color = palette(dark, "surface_alt");
    visuals.code_bg_color = palette(dark, "surface_alt");
    visuals.window_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    visuals.window_corner_radius = eframe::egui::CornerRadius::same(8);
    visuals.menu_corner_radius = eframe::egui::CornerRadius::same(8);
    visuals.widgets.noninteractive.bg_stroke =
        eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    visuals.widgets.noninteractive.weak_bg_fill = palette(dark, "surface_alt");
    visuals.widgets.inactive.weak_bg_fill = palette(dark, "surface_alt");
    visuals.widgets.inactive.bg_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    visuals.widgets.hovered.bg_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    // Cards/groups get 8px corners; interactive widgets get Fluent's 4px.
    visuals.widgets.noninteractive.corner_radius = eframe::egui::CornerRadius::same(8);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = eframe::egui::CornerRadius::same(4);
    }
    // Pin the egui theme first: set_visuals writes to the style for
    // ctx.theme() (system-detected, Dark by default at startup), which
    // would otherwise miss the style that actually renders.
    ctx.set_theme(if dark {
        eframe::egui::ThemePreference::Dark
    } else {
        eframe::egui::ThemePreference::Light
    });
    ctx.set_visuals(visuals);

    // Tighter, more consistent spacing (both themes).
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = eframe::egui::vec2(8.0, 6.0);
        style.spacing.button_padding = eframe::egui::vec2(10.0, 5.0);
        style.spacing.indent = 12.0;
        style.spacing.window_margin = eframe::egui::Margin::same(14);
    });
}

/// Page/section heading with a consistent size and breathing room.
pub(crate) fn section_heading(ui: &mut eframe::egui::Ui, text: &str, size: f32) {
    ui.add(eframe::egui::Label::new(
        eframe::egui::RichText::new(text).strong().size(size),
    ));
    ui.add_space(4.0);
}

pub(crate) fn lerp_color(
    a: eframe::egui::Color32,
    b: eframe::egui::Color32,
    t: f32,
) -> eframe::egui::Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    eframe::egui::Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Fluent-style card surface: lifted fill, hairline border, 8px corners.
pub(crate) fn card_frame(
    fill: eframe::egui::Color32,
    stroke: eframe::egui::Color32,
) -> eframe::egui::Frame {
    eframe::egui::Frame::new()
        .fill(fill)
        .stroke(eframe::egui::Stroke::new(1.0, stroke))
        .corner_radius(eframe::egui::CornerRadius::same(8))
        .inner_margin(16)
}

impl WinSetApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = load_settings(data::SETTINGS_JSON).unwrap_or_default();
        let backend = WindowsRegistry;
        let mut current = HashMap::new();
        for (i, setting) in settings.iter().enumerate() {
            let value = backend
                .read_value(setting.hive, &setting.key_path, &setting.value_name)
                .ok()
                .flatten();
            current.insert(i, value);
        }

        let ui_settings_path = Self::theme_pref_path();
        let saved = winset_core::theme::load_theme_preference(&ui_settings_path);
        let winget_include_versions =
            winset_core::theme::load_bool_preference(&ui_settings_path, "winget_include_versions")
                .unwrap_or(false);
        let winget_use_pinned =
            winset_core::theme::load_bool_preference(&ui_settings_path, "winget_use_pinned")
                .unwrap_or(false);
        let system_light = winset_windows::apps_use_light_theme().map(|l| if l { 1 } else { 0 });
        let resolved = winset_core::theme::resolve_theme(saved.as_deref(), system_light);
        let dark = resolved == "dark";
        apply_visuals(&cc.egui_ctx, dark);

        let mut app = Self {
            dark,
            tab: Tab::Home,
            status: "Ready".into(),
            busy: false,
            task_rx: None,
            settings,
            current,
            search: String::new(),
            expanded: HashSet::new(),
            edit_text: HashMap::new(),
            choice: HashMap::new(),
            numeric: HashMap::new(),
            edited: HashSet::new(),
            builtin_presets: data::builtin_presets(),
            user_presets: data::load_user_presets(),
            hovered_cards: HashSet::new(),
            wizard: None,
            history_rows: Vec::new(),
            selected_history: None,
            pending_revert: None,
            winget_exe: winget::find_winget(),
            winget_include_versions,
            winget_use_pinned,
            winget_pending: None,
            profile_import: None,
            focus_search: false,
            show_shortcuts: false,
            show_about: false,
        };
        app.refresh_history();
        app
    }

    pub fn theme_pref_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
            });
        base.join("WinSet").join("ui_settings.json")
    }

    pub fn toggle_theme(&mut self, ctx: &eframe::egui::Context) {
        self.dark = !self.dark;
        apply_visuals(ctx, self.dark);
        winset_core::theme::save_theme_preference(
            &Self::theme_pref_path(),
            if self.dark { "dark" } else { "light" },
        );
    }

    pub fn set_winget_include_versions(&mut self, value: bool) {
        self.winget_include_versions = value;
        winset_core::theme::save_bool_preference(
            &Self::theme_pref_path(),
            "winget_include_versions",
            value,
        );
    }

    pub fn set_winget_use_pinned(&mut self, value: bool) {
        self.winget_use_pinned = value;
        winset_core::theme::save_bool_preference(
            &Self::theme_pref_path(),
            "winget_use_pinned",
            value,
        );
    }

    pub fn switch_tab(&mut self, tab: Tab) {
        self.tab = tab;
        if tab == Tab::History {
            self.refresh_history();
        }
    }

    pub fn refresh_history(&mut self) {
        if let Ok(store) = HistoryStore::open_default() {
            self.history_rows = store.history(200).unwrap_or_default();
        }
    }

    pub fn refresh_presets(&mut self) {
        self.user_presets = data::load_user_presets();
    }

    /// Create (if needed) and open the user presets folder in Explorer.
    pub fn open_presets_folder(&mut self) {
        if !data::ensure_user_presets_dir() {
            self.status = "Failed to create presets folder.".into();
            return;
        }
        self.refresh_presets();
        match open_with_default_app(&data::user_presets_dir()) {
            Ok(()) => {
                self.status = format!(
                    "Presets folder opened: {}",
                    data::user_presets_dir().display()
                );
            }
            Err(e) => self.status = format!("Failed to open presets folder: {e}"),
        }
    }

    pub fn open_preset_wizard(&mut self) {
        self.switch_tab(Tab::Presets);
        self.wizard = Some(WizardState {
            name: String::new(),
            step2: false,
            selected: HashSet::new(),
            values: HashMap::new(),
        });
    }

    pub fn winget_export_action(&mut self, ctx: &eframe::egui::Context) {
        self.switch_tab(Tab::Apps);
        self.winget_export_dialog(ctx);
    }

    pub fn winget_import_action(&mut self) {
        self.switch_tab(Tab::Apps);
        self.winget_import_dialog();
    }

    pub fn launch_system_tool(&mut self, label: &str, exe: &str, args: &[&str]) {
        match launch_tool(exe, args) {
            Ok(()) => self.status = format!("Opened {label}"),
            Err(e) => self.status = format!("Failed to open {label}: {e}"),
        }
    }

    pub fn exit_requested(&mut self, ctx: &eframe::egui::Context) {
        if self.busy {
            self.status = EXIT_BUSY_STATUS.into();
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    pub fn expand_all_settings(&mut self) {
        self.switch_tab(Tab::Manual);
        self.expanded = (0..self.settings.len()).collect();
    }

    pub fn collapse_all_settings(&mut self) {
        self.switch_tab(Tab::Manual);
        self.expanded.clear();
    }

    /// Re-read current values without touching edit buffers or status.
    /// Called when a background batch task finishes so Manual, the
    /// wizard, and profile export don't keep showing pre-apply values.
    pub fn refresh_current_cache(&mut self) {
        let backend = WindowsRegistry;
        for (i, setting) in self.settings.iter().enumerate() {
            if let Ok(v) = backend.read_value(setting.hive, &setting.key_path, &setting.value_name)
            {
                self.current.insert(i, v);
            }
        }
    }

    /// Drop pending Manual edits after re-reading registry state.
    pub fn reload_current_values_quiet(&mut self) {
        self.refresh_current_cache();
        self.edit_text.clear();
        self.choice.clear();
        self.numeric.clear();
        self.edited.clear();
    }

    pub fn reload_current_values(&mut self) {
        self.reload_current_values_quiet();
        self.status = "Current values refreshed.".into();
    }

    /// Home / Options / Tools "Create Restore Point" handler.
    pub fn create_restore_point(&mut self, ctx: &eframe::egui::Context) {
        let ctx = ctx.clone();
        self.spawn_task(&ctx, move |tx| {
            let _ = tx.send(TaskMsg::Progress("Creating restore point…".into()));
            match winset_windows::system::create_restore_point("WinSet Manual Restore Point") {
                Ok(true) => "Restore point created.".to_string(),
                Ok(false) => "Restore point not created (not administrator).".to_string(),
                Err(e) => format!("Restore point failed: {e}"),
            }
        });
    }

    /// Run work on a background thread; progress/done arrive via channel.
    pub fn spawn_task<F>(&mut self, ctx: &eframe::egui::Context, work: F)
    where
        F: FnOnce(Sender<TaskMsg>) -> String + Send + 'static,
    {
        if self.busy {
            self.status = BUSY_STATUS.into();
            return;
        }
        self.busy = true;
        let (tx, rx) = channel::<TaskMsg>();
        self.task_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = work(tx.clone());
            let _ = tx.send(TaskMsg::Done(result));
            ctx.request_repaint();
        });
    }

    fn drain_tasks(&mut self, ctx: &eframe::egui::Context) {
        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        let Some(rx) = &self.task_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(TaskMsg::Progress(msg)) => self.status = msg,
                Ok(TaskMsg::Done(msg)) => {
                    self.status = msg;
                    self.busy = false;
                    self.task_rx = None;
                    self.refresh_current_cache();
                    self.refresh_history();
                    break;
                }
                Err(_) => break,
            }
        }
    }

    /// Prefill for an editable field: absent values stay empty so an
    /// untouched Apply cannot write the literal string `"N/A"`.
    pub fn editable_value(value: &Option<RegistryValue>) -> String {
        winset_core::value_text::format_optional(value).unwrap_or_default()
    }

    /// Synchronous single-setting apply (instant registry writes).
    pub fn apply_setting_now(&mut self, index: usize, value: RegistryValue) {
        let Some(setting) = self.settings.get(index).cloned() else {
            return;
        };
        let old = self.current.get(&index).cloned().unwrap_or(None);
        let result = apply_registry_value(
            &setting.id,
            setting.hive,
            &setting.key_path,
            &setting.value_name,
            &value,
        );
        let success = result.is_ok();
        if let Ok(store) = HistoryStore::open_default() {
            let old_text = winset_core::value_text::format_optional(&old);
            let new_text = winset_core::value_text::format_optional(&Some(value.clone()));
            let _ = store.log_change(
                &setting.id,
                &setting.name,
                setting.hive,
                &setting.key_path,
                &setting.value_name,
                setting.value_type.registry_name(),
                old_text.as_deref(),
                new_text.as_deref(),
                success,
            );
        }
        if success {
            self.current.insert(index, Some(value));
            self.status = format!("Applied '{}'.", setting.name);
        } else if let Err(e) = result {
            self.status = format!("Failed to apply '{}': {e}", setting.name);
        }
        self.refresh_history();
    }

    /// Batch apply on a background thread: restore point first, then
    /// write + log each target (Python preset/profile semantics).
    pub fn spawn_apply_targets(
        &mut self,
        ctx: &eframe::egui::Context,
        label: String,
        targets: Vec<ApplyTarget>,
    ) {
        let history_path = crate::history::default_history_path();
        self.spawn_task(ctx, move |tx| {
            let send = |msg: String| {
                let _ = tx.send(TaskMsg::Progress(msg));
            };
            send("Creating restore point…".into());
            let restored = winset_windows::system::create_restore_point(&format!(
                "WinSet Before Apply: {label}"
            ))
            .unwrap_or(false);
            if !restored {
                send("Restore point not created (not admin or failed); continuing.".into());
            }
            let backend = WindowsRegistry;
            let store = HistoryStore::open(&history_path).ok();
            let (mut ok_count, mut fail_count) = (0usize, 0usize);
            for target in &targets {
                send(format!("Applying '{}'…", target.name));
                let old = backend
                    .read_value(target.hive, &target.key_path, &target.value_name)
                    .ok()
                    .flatten();
                let result = apply_registry_value(
                    &target.id,
                    target.hive,
                    &target.key_path,
                    &target.value_name,
                    &target.value,
                );
                let success = result.is_ok();
                if let Some(store) = &store {
                    let old_text = winset_core::value_text::format_optional(&old);
                    let new_text =
                        winset_core::value_text::format_optional(&Some(target.value.clone()));
                    let _ = store.log_change(
                        &target.id,
                        &target.name,
                        target.hive,
                        &target.key_path,
                        &target.value_name,
                        target.value_type.registry_name(),
                        old_text.as_deref(),
                        new_text.as_deref(),
                        success,
                    );
                }
                if success {
                    ok_count += 1;
                } else {
                    fail_count += 1;
                }
            }
            format!("Applied {ok_count} settings from '{label}' ({fail_count} failed).")
        });
    }

    pub fn export_profile_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export WinSet Profile")
            .set_file_name("winset_profile.json")
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let mut profile = Profile {
            name: "WinSet Export".into(),
            created: crate::history::chrono_now(),
            modified: crate::history::chrono_now(),
            version: "1.0".into(),
            windows_version: String::new(),
            description: String::new(),
            tags: Vec::new(),
            settings: BTreeMap::new(),
        };
        for (i, setting) in self.settings.iter().enumerate() {
            let Some(Some(value)) = self.current.get(&i) else {
                continue;
            };
            profile.settings.insert(
                setting.id.clone(),
                ProfileSetting {
                    id: setting.id.clone(),
                    name: setting.name.clone(),
                    description: setting.description.clone(),
                    value: value.to_json(),
                    category: setting.category.as_str().to_string(),
                    setting_type: "registry".into(),
                    requires_admin: true,
                    requires_restart: false,
                    hive: setting.hive.registry_name().to_string(),
                    key_path: setting.key_path.clone(),
                    value_name: setting.value_name.clone(),
                    value_type: setting.value_type.registry_name().to_string(),
                    is_expanded: false,
                },
            );
        }
        match std::fs::write(&path, profile.to_json_string()) {
            Ok(()) => {
                self.status = format!(
                    "Profile saved to {} ({} settings).",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    profile.settings.len()
                )
            }
            Err(e) => self.status = format!("Export failed: {e}"),
        }
    }

    pub fn import_profile_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import WinSet Profile")
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| Profile::from_json_str(&text).map_err(|e| e.to_string()))
        {
            Ok(profile) => {
                let selected: HashSet<String> = profile.settings.keys().cloned().collect();
                self.profile_import = Some(ProfileImportState {
                    path,
                    profile,
                    selected,
                });
            }
            Err(e) => self.status = format!("Import failed: {e}"),
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        eframe::egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if menu_item(ui, "Export Profile…", Some("Ctrl+E")) {
                    ui.close();
                    self.export_profile_dialog();
                }
                if menu_item(ui, "Import Profile…", Some("Ctrl+O")) {
                    ui.close();
                    self.import_profile_dialog();
                }
                if menu_item_enabled(ui, "Export Winget Apps…", None, !self.busy) {
                    ui.close();
                    self.winget_export_action(&ctx);
                }
                if menu_item_enabled(ui, "Import Winget Apps…", None, !self.busy) {
                    ui.close();
                    self.winget_import_action();
                }
                if menu_item(ui, "Create Custom Preset…", None) {
                    ui.close();
                    self.open_preset_wizard();
                }
                if menu_item(ui, "Open Presets Folder", None) {
                    ui.close();
                    self.open_presets_folder();
                }
                ui.separator();
                if menu_item(ui, "Exit", None) {
                    ui.close();
                    self.exit_requested(&ctx);
                }
            });
            ui.menu_button("Options", |ui| {
                if menu_check(ui, "Dark Mode", self.dark) {
                    ui.close();
                    self.toggle_theme(&ctx);
                }
                if menu_item_enabled(ui, "Create Restore Point…", None, !self.busy) {
                    ui.close();
                    self.create_restore_point(&ctx);
                }
                if menu_item(ui, "Refresh Current Values", None) {
                    ui.close();
                    self.reload_current_values();
                }
                if menu_item(ui, "Refresh Presets", None) {
                    ui.close();
                    self.refresh_presets();
                }
                if menu_item(ui, "Refresh History", None) {
                    ui.close();
                    self.refresh_history();
                }
                ui.separator();
                if menu_check(
                    ui,
                    "Pin exact versions on Winget export",
                    self.winget_include_versions,
                ) {
                    ui.close();
                    let value = !self.winget_include_versions;
                    self.set_winget_include_versions(value);
                }
                if menu_check(
                    ui,
                    "Use pinned versions on Winget import",
                    self.winget_use_pinned,
                ) {
                    ui.close();
                    let value = !self.winget_use_pinned;
                    self.set_winget_use_pinned(value);
                }
            });
            ui.menu_button("View", |ui| {
                for (label, shortcut, tab) in [
                    ("Home", "Ctrl+1", Tab::Home),
                    ("Presets", "Ctrl+2", Tab::Presets),
                    ("Manual Configuration", "Ctrl+3", Tab::Manual),
                    ("Apps (Winget)", "Ctrl+4", Tab::Apps),
                    ("History", "Ctrl+5", Tab::History),
                ] {
                    if menu_radio(ui, label, shortcut, self.tab == tab) {
                        ui.close();
                        self.switch_tab(tab);
                    }
                }
                ui.separator();
                if menu_item(ui, "Focus Search", Some("Ctrl+F")) {
                    ui.close();
                    self.focus_search = true;
                }
                if menu_item(ui, "Expand All Settings", Some("Ctrl+Shift+E")) {
                    ui.close();
                    self.expand_all_settings();
                }
                if menu_item(ui, "Collapse All Settings", Some("Ctrl+Shift+C")) {
                    ui.close();
                    self.collapse_all_settings();
                }
            });
            ui.menu_button("Tools", |ui| {
                if menu_item_enabled(ui, "Create Restore Point…", None, !self.busy) {
                    ui.close();
                    self.create_restore_point(&ctx);
                }
                if menu_item(ui, "Export Profile…", None) {
                    ui.close();
                    self.export_profile_dialog();
                }
                if menu_item(ui, "Import Profile…", None) {
                    ui.close();
                    self.import_profile_dialog();
                }
                if menu_item_enabled(ui, "Backup Winget Apps…", None, !self.busy) {
                    ui.close();
                    self.winget_export_action(&ctx);
                }
                if menu_item_enabled(ui, "Restore Winget Apps…", None, !self.busy) {
                    ui.close();
                    self.winget_import_action();
                }
                ui.separator();
                for &(label, exe, args) in SYSTEM_TOOLS {
                    if menu_item(ui, label, None) {
                        ui.close();
                        self.launch_system_tool(label, exe, args);
                    }
                }
            });
            ui.menu_button("Help", |ui| {
                if menu_item(ui, "Keyboard Shortcuts", None) {
                    ui.close();
                    self.show_shortcuts = true;
                }
                if menu_item(ui, "About WinSet", None) {
                    ui.close();
                    self.show_about = true;
                }
            });
        });
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let consume = |modifiers: Modifiers, key: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };

        if consume(ctrl, Key::F) {
            self.focus_search = true;
        }
        if ctx.text_edit_focused() {
            return;
        }
        // Most specific first: consume_key ignores extra Shift/Alt when
        // the pattern does not require them.
        if consume(ctrl_shift, Key::E) {
            self.expand_all_settings();
        } else if consume(ctrl, Key::E) {
            self.export_profile_dialog();
        }
        if consume(ctrl_shift, Key::C) {
            self.collapse_all_settings();
        }
        if consume(ctrl, Key::O) {
            self.import_profile_dialog();
        }
        for (key, tab) in [
            (Key::Num1, Tab::Home),
            (Key::Num2, Tab::Presets),
            (Key::Num3, Tab::Manual),
            (Key::Num4, Tab::Apps),
            (Key::Num5, Tab::History),
        ] {
            if consume(ctrl, key) {
                self.switch_tab(tab);
            }
        }
    }

    fn shortcuts_window(&mut self, ctx: &Context) {
        if !self.show_shortcuts {
            return;
        }
        let mut open = true;
        eframe::egui::Window::new("Keyboard Shortcuts")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                eframe::egui::Grid::new("shortcuts_grid")
                    .num_columns(2)
                    .spacing([24.0, 6.0])
                    .show(ui, |ui| {
                        for (keys, action) in [
                            ("Ctrl+1", "Home"),
                            ("Ctrl+2", "Presets"),
                            ("Ctrl+3", "Manual Configuration"),
                            ("Ctrl+4", "Apps (Winget)"),
                            ("Ctrl+5", "History"),
                            ("Ctrl+E", "Export Profile"),
                            ("Ctrl+O", "Import Profile"),
                            ("Ctrl+F", "Focus Search"),
                            ("Ctrl+Shift+E", "Expand All Settings"),
                            ("Ctrl+Shift+C", "Collapse All Settings"),
                        ] {
                            ui.label(eframe::egui::RichText::new(keys).strong());
                            ui.label(action);
                            ui.end_row();
                        }
                    });
            });
        self.show_shortcuts = open;
    }

    fn about_window(&mut self, ctx: &Context) {
        if !self.show_about {
            return;
        }
        let mut open = true;
        eframe::egui::Window::new("About WinSet")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.add(eframe::egui::Label::new(
                    eframe::egui::RichText::new("WinSet").strong().size(20.0),
                ));
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.label(
                    "Windows Configuration Toolkit — backup, restore, and optimize your Windows experience.",
                );
            });
        self.show_about = open;
    }
}

pub fn open_with_default_app(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        // `Command::new(path)` cannot spawn a directory. explorer.exe
        // opens folders (and hands files to their default handler).
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err(format!(
            "opening {} is not supported on this platform",
            path.display()
        ))
    }
}

/// Launch one of the Home → System Tools entries by executable
/// (so `.msc`/`.cpl` files go through the right host: `mmc.exe`,
/// `control.exe`). Reports a spawn failure instead of claiming success.
pub fn launch_tool(exe: &str, args: &[&str]) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new(exe)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (exe, args);
        Err("not supported on this platform".to_string())
    }
}

/// Write a registry target, except the active power plan: its
/// `ActivePowerScheme` value can be read-only on Server SKUs, so use
/// the supported `powercfg /setactive` command instead. History
/// logging still uses the typed value and the existing registry path.
pub(crate) fn apply_registry_value(
    setting_id: &str,
    hive: Hive,
    key_path: &str,
    value_name: &str,
    value: &RegistryValue,
) -> CoreResult<()> {
    if setting_id == "active_power_plan" || value_name.eq_ignore_ascii_case("ActivePowerScheme") {
        return match value {
            RegistryValue::Sz(guid) => PowerShellRunner::default().set_power_plan(guid),
            _ => Err(CoreError::Validation(
                "Active power plan must be a GUID string".into(),
            )),
        };
    }
    WindowsRegistry.write_value(hive, key_path, value_name, value)
}

fn menu_item(ui: &mut Ui, label: &str, shortcut: Option<&str>) -> bool {
    let mut button = Button::new(label);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(shortcut);
    }
    ui.add(button).clicked()
}

fn menu_item_enabled(ui: &mut Ui, label: &str, shortcut: Option<&str>, enabled: bool) -> bool {
    let mut button = Button::new(label);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(shortcut);
    }
    let response = ui.add_enabled(enabled, button);
    let response = if enabled {
        response
    } else {
        response.on_disabled_hover_text(BUSY_TOOLTIP)
    };
    response.clicked()
}

fn menu_check(ui: &mut Ui, label: &str, checked: bool) -> bool {
    let text = if checked {
        format!("✓ {label}")
    } else {
        format!("   {label}")
    };
    ui.add(Button::new(text).selected(checked)).clicked()
}

fn menu_radio(ui: &mut Ui, label: &str, shortcut: &str, selected: bool) -> bool {
    let marker = if selected { "●" } else { "○" };
    ui.add(Button::new(format!("{marker} {label}")).shortcut_text(shortcut))
        .clicked()
}

impl eframe::App for WinSetApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && self.busy {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.status = EXIT_BUSY_STATUS.into();
        }
    }

    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_tasks(ui.ctx());

        let ctx = ui.ctx().clone();
        self.handle_shortcuts(&ctx);

        let menu_frame = eframe::egui::Frame::side_top_panel(ui.style())
            .inner_margin(eframe::egui::Margin::symmetric(8, 2));
        eframe::egui::Panel::top("menu_bar")
            .frame(menu_frame)
            .show(ui, |ui| {
                self.menu_bar(ui);
            });

        let nav_frame = eframe::egui::Frame::side_top_panel(ui.style())
            .fill(palette(self.dark, "surface_alt"))
            .inner_margin(eframe::egui::Margin::symmetric(12, 12));
        eframe::egui::Panel::left("nav")
            .frame(nav_frame)
            .exact_size(212.0)
            .resizable(false)
            .show(ui, |ui| {
                let nav_width = ui.available_width();
                ui.add_space(6.0);
                ui.add(eframe::egui::Label::new(
                    eframe::egui::RichText::new("WinSet").strong().size(16.0),
                ));
                ui.label(
                    eframe::egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .color(palette(self.dark, "muted")),
                );
                ui.add_space(14.0);
                let search_resp = ui.add(
                    eframe::egui::TextEdit::singleline(&mut self.search)
                        .id(eframe::egui::Id::unique("sidebar_search"))
                        .hint_text("Find a setting")
                        .desired_width(nav_width),
                );
                if self.focus_search {
                    search_resp.request_focus();
                    self.focus_search = false;
                }
                if search_resp.changed() && !self.search.is_empty() {
                    self.switch_tab(Tab::Manual);
                }
                ui.add_space(12.0);
                for (tab, icon, label, hint) in [
                    (Tab::Home, "⌂", "Home", "Home (Ctrl+1)"),
                    (Tab::Presets, "▦", "Presets", "Presets (Ctrl+2)"),
                    (
                        Tab::Manual,
                        "⚙",
                        "Manual Configuration",
                        "Manual Configuration (Ctrl+3)",
                    ),
                    (Tab::Apps, "⊞", "Apps (Winget)", "Apps (Winget) (Ctrl+4)"),
                    (Tab::History, "↺", "History", "History (Ctrl+5)"),
                ] {
                    let selected = self.tab == tab;
                    let response = ui.add_sized(
                        [nav_width, 34.0],
                        eframe::egui::Button::selectable(selected, format!("{icon}  {label}")),
                    );
                    if response.clicked() {
                        self.switch_tab(tab);
                    }
                    response.on_hover_text(hint);
                }
                ui.with_layout(
                    eframe::egui::Layout::bottom_up(eframe::egui::Align::LEFT),
                    |ui| {
                        // Bottom-up: first space lands below the button,
                        // second (after it) above — proper panel padding
                        // instead of the frame's 2px bottom margin.
                        ui.add_space(12.0);
                        let label = if self.dark {
                            "☀ Light mode"
                        } else {
                            "☾ Dark mode"
                        };
                        if ui
                            .add_sized([nav_width, 34.0], eframe::egui::Button::new(label))
                            .clicked()
                        {
                            self.toggle_theme(ui.ctx());
                        }
                        ui.add_space(12.0);
                    },
                );
            });

        eframe::egui::Panel::bottom("status")
            .frame(
                eframe::egui::Frame::side_top_panel(ui.style())
                    .inner_margin(eframe::egui::Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    let (dot_rect, _) = ui.allocate_exact_size(
                        eframe::egui::vec2(8.0, 8.0),
                        eframe::egui::Sense::hover(),
                    );
                    let dot_color = if self.busy {
                        eframe::egui::Color32::from_rgb(210, 153, 34)
                    } else {
                        eframe::egui::Color32::from_rgb(46, 160, 67)
                    };
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.0, dot_color);
                    ui.add_space(2.0);
                    if self.busy {
                        ui.spinner();
                    }
                    ui.label(
                        eframe::egui::RichText::new(&self.status)
                            .color(palette(self.dark, "muted")),
                    );
                });
            });

        eframe::egui::CentralPanel::default()
            .frame(
                eframe::egui::Frame::central_panel(ui.style())
                    .inner_margin(eframe::egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                ui.add_space(6.0);
                match self.tab {
                    Tab::Home => self.home_view(ui),
                    Tab::Presets => self.presets_view(ui),
                    Tab::Manual => self.manual_view(ui),
                    Tab::Apps => self.apps_view(ui),
                    Tab::History => self.history_view(ui),
                }
            });

        self.profile_import_window(ui.ctx());
        self.preset_wizard_window(ui.ctx());
        self.winget_selection_window(ui.ctx());
        self.shortcuts_window(ui.ctx());
        self.about_window(ui.ctx());
    }
}

impl WinSetApp {
    fn home_view(&mut self, ui: &mut eframe::egui::Ui) {
        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(eframe::egui::Label::new(
                    eframe::egui::RichText::new("WinSet").strong().size(20.0),
                ));
                ui.label(
                    eframe::egui::RichText::new(
                        "Windows Configuration Toolkit — backup, restore, and optimize your Windows experience.",
                    )
                    .color(palette(self.dark, "muted")),
                );
                ui.add_space(14.0);
                let fill = ui.visuals().window_fill;
                let stroke = ui.visuals().widgets.noninteractive.bg_stroke.color;
                let stats = [
                    (self.settings.len().to_string(), "Settings"),
                    (
                        format!("{}", self.builtin_presets.len() + self.user_presets.len()),
                        "Presets",
                    ),
                    (self.history_rows.len().to_string(), "Recorded changes"),
                ];
                ui.columns(2, |cols| {
                    let _ = card_frame(fill, stroke).show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        section_heading(ui, "Quick Actions", 14.0);
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.0],
                                eframe::egui::Button::new("Export Settings"),
                            )
                            .clicked()
                        {
                            self.export_profile_dialog();
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.0],
                                eframe::egui::Button::new("Import Settings"),
                            )
                            .clicked()
                        {
                            self.import_profile_dialog();
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.0],
                                eframe::egui::Button::new("Create Restore Point"),
                            )
                            .clicked()
                        {
                            self.create_restore_point(ui.ctx());
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.0],
                                eframe::egui::Button::new("Backup Winget Apps"),
                            )
                            .clicked()
                        {
                            self.winget_export_action(ui.ctx());
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.0],
                                eframe::egui::Button::new("Restore Winget Apps"),
                            )
                            .clicked()
                        {
                            self.winget_import_action();
                        }
                        // Match the six-row System Tools card height.
                        ui.add_space(32.0 + ui.spacing().item_spacing.y);
                    });
                    let _ = card_frame(fill, stroke).show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        section_heading(ui, "System Tools", 14.0);
                        for &(label, exe, args) in SYSTEM_TOOLS {
                            if ui
                                .add_sized(
                                    [ui.available_width(), 32.0],
                                    eframe::egui::Button::new(label),
                                )
                                .clicked()
                            {
                                self.launch_system_tool(label, exe, args);
                            }
                        }
                    });
                });
                ui.add_space(14.0);
                ui.columns(3, |cols| {
                    for (idx, (value, caption)) in stats.iter().enumerate() {
                        let _ = card_frame(fill, stroke).show(&mut cols[idx], |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(eframe::egui::RichText::new(value).strong().size(22.0));
                            ui.label(
                                eframe::egui::RichText::new(*caption)
                                    .color(palette(self.dark, "muted")),
                            );
                        });
                    }
                });
            });
    }
}
