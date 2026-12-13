//! Application state, shell (header/tabs/status), theme handling,
//! background-task plumbing, and the Home tab.

use crate::data;
use crate::history::HistoryStore;
use crate::winget::{self, WingetPackage};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use winset_core::platform::RegistryBackend;
use winset_core::preset::Preset;
use winset_core::profile::{Profile, ProfileSetting};
use winset_core::settings::{load_settings, RegistryValue, Setting};
use winset_windows::registry::WindowsRegistry;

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
    visuals.selection.bg_fill = palette(dark, "accent");
    visuals.selection.stroke.color = palette(dark, "accent");
    visuals.hyperlink_color = palette(dark, "accent");
    // Selected nav pills/buttons: tinted fill that keeps text readable
    // in both themes (raw accent is too saturated behind dark text).
    if dark {
        // NOTE: do not touch active.fg_stroke here — egui derives
        // strong-text color from it, so a dark value would make every
        // strong label near-black on dark backgrounds.
        visuals.widgets.active.bg_fill = palette(dark, "accent");
    } else {
        let tint = lerp_color(palette(dark, "accent"), eframe::egui::Color32::WHITE, 0.55);
        visuals.selection.bg_fill = tint;
        visuals.widgets.active.bg_fill = tint;
        visuals.widgets.active.fg_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "fg"));
    }
    // Sleeker surfaces: lifted text fields, subtle borders, rounder corners.
    visuals.extreme_bg_color = palette(dark, "field_bg");
    visuals.faint_bg_color = palette(dark, "surface_alt");
    visuals.code_bg_color = palette(dark, "surface_alt");
    visuals.window_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    visuals.window_corner_radius = eframe::egui::CornerRadius::same(10);
    visuals.menu_corner_radius = eframe::egui::CornerRadius::same(8);
    visuals.widgets.noninteractive.bg_stroke =
        eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    visuals.widgets.noninteractive.weak_bg_fill = palette(dark, "surface_alt");
    visuals.widgets.inactive.weak_bg_fill = palette(dark, "surface_alt");
    visuals.widgets.inactive.bg_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    visuals.widgets.hovered.bg_stroke = eframe::egui::Stroke::new(1.0, palette(dark, "border"));
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = eframe::egui::CornerRadius::same(6);
    }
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
    ui.horizontal(|ui| {
        let (bar, _) =
            ui.allocate_exact_size(eframe::egui::vec2(4.0, size), eframe::egui::Sense::hover());
        ui.painter().rect_filled(
            bar,
            eframe::egui::CornerRadius::same(2),
            ui.visuals().hyperlink_color,
        );
        ui.add(eframe::egui::Label::new(
            eframe::egui::RichText::new(text).strong().size(size),
        ));
    });
    ui.add_space(3.0);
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

/// Points around a rounded rectangle's perimeter, in order.
fn rounded_rect_outline(rect: eframe::egui::Rect, radius: f32) -> Vec<eframe::egui::Pos2> {
    let mut points = Vec::new();
    let corners = [
        (
            eframe::egui::pos2(rect.min.x + radius, rect.min.y + radius),
            std::f32::consts::PI,
        ),
        (
            eframe::egui::pos2(rect.max.x - radius, rect.min.y + radius),
            std::f32::consts::FRAC_PI_2 * 3.0,
        ),
        (
            eframe::egui::pos2(rect.max.x - radius, rect.max.y - radius),
            0.0,
        ),
        (
            eframe::egui::pos2(rect.min.x + radius, rect.max.y - radius),
            std::f32::consts::FRAC_PI_2,
        ),
    ];
    for (center, start) in corners {
        for i in 0..=6 {
            let angle = start + (i as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
            points.push(center + eframe::egui::vec2(angle.cos(), angle.sin()) * radius);
        }
    }
    points
}

/// Paints a horizontal two-stop gradient inside a rounded rect
/// (triangle-fan mesh with per-vertex colors).
pub(crate) fn paint_gradient_rect(
    painter: &eframe::egui::Painter,
    rect: eframe::egui::Rect,
    radius: f32,
    from: eframe::egui::Color32,
    to: eframe::egui::Color32,
) {
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let outline = rounded_rect_outline(rect, radius);
    let color_at = |x: f32| {
        let t = ((x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
        lerp_color(from, to, t)
    };
    let mut mesh = eframe::epaint::Mesh::default();
    mesh.vertices.push(eframe::epaint::Vertex::untextured(
        rect.center(),
        color_at(rect.center().x),
    ));
    for point in &outline {
        mesh.vertices.push(eframe::epaint::Vertex::untextured(
            *point,
            color_at(point.x),
        ));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.indices.push(0);
        mesh.indices.push(1 + i);
        mesh.indices.push(1 + (i + 1) % n);
    }
    painter.add(eframe::epaint::Shape::mesh(mesh));
}

/// Primary action button painted as a horizontal accent gradient with
/// rounded corners; brightens on hover and darkens while pressed.
pub(crate) struct GradientButton {
    text: String,
    size: eframe::egui::Vec2,
    from: eframe::egui::Color32,
    to: eframe::egui::Color32,
    fg: eframe::egui::Color32,
}

impl GradientButton {
    pub fn new(
        text: &str,
        size: eframe::egui::Vec2,
        from: eframe::egui::Color32,
        to: eframe::egui::Color32,
        fg: eframe::egui::Color32,
    ) -> Self {
        Self {
            text: text.to_string(),
            size,
            from,
            to,
            fg,
        }
    }
}

impl eframe::egui::Widget for GradientButton {
    fn ui(self, ui: &mut eframe::egui::Ui) -> eframe::egui::Response {
        let (rect, response) = ui.allocate_exact_size(self.size, eframe::egui::Sense::click());
        let (mut from, mut to) = (self.from, self.to);
        if !ui.is_enabled() {
            let gray = eframe::egui::Color32::GRAY;
            from = lerp_color(from, gray, 0.55);
            to = lerp_color(to, gray, 0.55);
        } else if response.is_pointer_button_down_on() {
            from = lerp_color(from, eframe::egui::Color32::BLACK, 0.18);
            to = lerp_color(to, eframe::egui::Color32::BLACK, 0.18);
        } else if response.hovered() {
            from = lerp_color(from, eframe::egui::Color32::WHITE, 0.14);
            to = lerp_color(to, eframe::egui::Color32::WHITE, 0.14);
        }
        paint_gradient_rect(ui.painter(), rect, 8.0, from, to);
        let painter = ui.painter();
        painter.text(
            rect.center(),
            eframe::egui::Align2::CENTER_CENTER,
            &self.text,
            eframe::egui::FontId::proportional(14.0),
            self.fg,
        );
        response.widget_info(|| {
            eframe::egui::WidgetInfo::labeled(
                eframe::egui::Role::Button,
                ui.is_enabled(),
                self.text.clone(),
            )
        });
        response
    }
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

        let saved = winset_core::theme::load_theme_preference(&Self::theme_pref_path());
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
            winget_include_versions: false,
            winget_use_pinned: false,
            winget_pending: None,
            profile_import: None,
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

    pub fn refresh_history(&mut self) {
        if let Ok(store) = HistoryStore::open_default() {
            self.history_rows = store.history(200).unwrap_or_default();
        }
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

    pub fn reload_current_values(&mut self) {
        let backend = WindowsRegistry;
        for (i, setting) in self.settings.iter().enumerate() {
            if let Ok(v) = backend.read_value(setting.hive, &setting.key_path, &setting.value_name)
            {
                self.current.insert(i, v);
            }
        }
        self.edit_text.clear();
        self.choice.clear();
        self.numeric.clear();
        self.edited.clear();
        self.status = "Current values refreshed.".into();
    }

    /// Run work on a background thread; progress/done arrive via channel.
    pub fn spawn_task<F>(&mut self, ctx: &eframe::egui::Context, work: F)
    where
        F: FnOnce(Sender<TaskMsg>) -> String + Send + 'static,
    {
        if self.busy {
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

    /// Display string for a registry value (history + current column).
    pub fn display_value(value: &Option<RegistryValue>) -> String {
        winset_core::value_text::format_optional(value).unwrap_or_else(|| "N/A".to_string())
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
        let backend = WindowsRegistry;
        let old = self.current.get(&index).cloned().unwrap_or(None);
        let result =
            backend.write_value(setting.hive, &setting.key_path, &setting.value_name, &value);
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
                let result = backend.write_value(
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
}

pub fn open_with_default_app(path: &Path) {
    #[cfg(windows)]
    {
        // `Command::new(path)` cannot spawn a directory. explorer.exe
        // opens folders (and hands files to their default handler).
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

pub fn launch_tool(tool: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new(tool).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = tool;
    }
}

impl eframe::App for WinSetApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_tasks(ui.ctx());

        for (key, tab) in [
            (eframe::egui::Key::Num1, Tab::Home),
            (eframe::egui::Key::Num2, Tab::Presets),
            (eframe::egui::Key::Num3, Tab::Manual),
            (eframe::egui::Key::Num4, Tab::Apps),
            (eframe::egui::Key::Num5, Tab::History),
        ] {
            if ui.ctx().input(|i| i.key_pressed(key)) {
                self.tab = tab;
                if tab == Tab::History {
                    self.refresh_history();
                }
            }
        }

        let nav_frame =
            eframe::egui::Frame::side_top_panel(ui.style()).fill(palette(self.dark, "surface_alt"));
        eframe::egui::Panel::left("nav")
            .frame(nav_frame)
            .exact_size(188.0)
            .resizable(false)
            .show(ui, |ui| {
                let nav_width = ui.available_width();
                let (band, _) = ui.allocate_exact_size(
                    eframe::egui::vec2(nav_width, 58.0),
                    eframe::egui::Sense::hover(),
                );
                let (band_from, band_to) = if self.dark {
                    (
                        palette(self.dark, "accent"),
                        lerp_color(
                            palette(self.dark, "accent_active"),
                            palette(self.dark, "accent"),
                            0.35,
                        ),
                    )
                } else {
                    (
                        lerp_color(
                            palette(self.dark, "accent"),
                            eframe::egui::Color32::WHITE,
                            0.12,
                        ),
                        palette(self.dark, "accent_pressed"),
                    )
                };
                let band_fg = palette(self.dark, "accent_fg");
                paint_gradient_rect(ui.painter(), band, 8.0, band_from, band_to);
                let painter = ui.painter();
                painter.text(
                    band.min + eframe::egui::vec2(12.0, 10.0),
                    eframe::egui::Align2::LEFT_TOP,
                    "WinSet",
                    eframe::egui::FontId::proportional(20.0),
                    band_fg,
                );
                painter.text(
                    band.min + eframe::egui::vec2(12.0, 36.0),
                    eframe::egui::Align2::LEFT_TOP,
                    format!("v{}", env!("CARGO_PKG_VERSION")),
                    eframe::egui::FontId::proportional(12.0),
                    band_fg,
                );
                ui.add_space(14.0);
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
                        self.tab = tab;
                        if tab == Tab::History {
                            self.refresh_history();
                        }
                    }
                    response.on_hover_text(hint);
                }
                ui.with_layout(
                    eframe::egui::Layout::bottom_up(eframe::egui::Align::LEFT),
                    |ui| {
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
                    },
                );
            });

        eframe::egui::Panel::bottom("status").show(ui, |ui| {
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
                    eframe::egui::RichText::new(&self.status).color(palette(self.dark, "muted")),
                );
            });
        });

        eframe::egui::CentralPanel::default().show(ui, |ui| {
            // Subtle vertical gradient wash: layered material feel
            // without a real backdrop effect.
            let rect = ui.max_rect();
            let top = palette(self.dark, "bg");
            let bottom = palette(self.dark, "surface_alt");
            let painter = ui.painter();
            let steps = 24;
            for i in 0..steps {
                let y0 = rect.min.y + rect.height() * i as f32 / steps as f32;
                let y1 = rect.min.y + rect.height() * (i + 1) as f32 / steps as f32;
                painter.rect_filled(
                    eframe::egui::Rect::from_min_max(
                        eframe::egui::pos2(rect.min.x, y0),
                        eframe::egui::pos2(rect.max.x, y1),
                    ),
                    eframe::egui::CornerRadius::ZERO,
                    lerp_color(top, bottom, i as f32 / steps as f32),
                );
            }
            // Soft accent glow in the top-right corner.
            let accent = palette(self.dark, "accent");
            let glow = eframe::egui::Color32::from_rgba_unmultiplied(
                accent.r(),
                accent.g(),
                accent.b(),
                24,
            );
            painter.circle_filled(
                eframe::egui::pos2(rect.max.x - 40.0, rect.min.y + 30.0),
                210.0,
                glow,
            );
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
    }
}

impl WinSetApp {
    fn home_view(&mut self, ui: &mut eframe::egui::Ui) {
        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (hero, _) = ui.allocate_exact_size(
                    eframe::egui::vec2(ui.available_width(), 78.0),
                    eframe::egui::Sense::hover(),
                );
                let (hero_from, hero_to) = if self.dark {
                    (
                        palette(self.dark, "accent"),
                        lerp_color(
                            palette(self.dark, "accent_active"),
                            palette(self.dark, "accent"),
                            0.35,
                        ),
                    )
                } else {
                    (
                        lerp_color(
                            palette(self.dark, "accent"),
                            eframe::egui::Color32::WHITE,
                            0.12,
                        ),
                        palette(self.dark, "accent_pressed"),
                    )
                };
                paint_gradient_rect(ui.painter(), hero, 10.0, hero_from, hero_to);
                let hero_fg = palette(self.dark, "accent_fg");
                let painter = ui.painter();
                painter.text(
                    hero.min + eframe::egui::vec2(16.0, 13.0),
                    eframe::egui::Align2::LEFT_TOP,
                    "WinSet",
                    eframe::egui::FontId::proportional(22.0),
                    hero_fg,
                );
                painter.text(
                    hero.min + eframe::egui::vec2(16.0, 45.0),
                    eframe::egui::Align2::LEFT_TOP,
                    "Windows Configuration Toolkit — backup, restore, and optimize your Windows experience.",
                    eframe::egui::FontId::proportional(13.0),
                    hero_fg,
                );
                ui.add_space(12.0);
                ui.group(|ui| {
                    ui.set_width(224.0);
                    section_heading(ui, "Quick Actions", 15.0);
                    if ui
                        .add_sized([200.0, 24.0], eframe::egui::Button::new("Export Settings"))
                        .clicked()
                    {
                        self.export_profile_dialog();
                    }
                    if ui
                        .add_sized([200.0, 24.0], eframe::egui::Button::new("Import Settings"))
                        .clicked()
                    {
                        self.import_profile_dialog();
                    }
                    if ui
                        .add_sized(
                            [200.0, 24.0],
                            eframe::egui::Button::new("Create Restore Point"),
                        )
                        .clicked()
                    {
                        let ctx = ui.ctx().clone();
                        self.spawn_task(&ctx, move |tx| {
                            let _ = tx.send(TaskMsg::Progress("Creating restore point…".into()));
                            match winset_windows::system::create_restore_point(
                                "WinSet Manual Restore Point",
                            ) {
                                Ok(true) => "Restore point created.".to_string(),
                                Ok(false) => "Restore point not created (not administrator).".to_string(),
                                Err(e) => format!("Restore point failed: {e}"),
                            }
                        });
                    }
                    if ui
                        .add_sized([200.0, 24.0], eframe::egui::Button::new("Backup Winget Apps"))
                        .clicked()
                    {
                        self.tab = Tab::Apps;
                        self.winget_export_dialog(ui.ctx());
                    }
                    if ui
                        .add_sized([200.0, 24.0], eframe::egui::Button::new("Restore Winget Apps"))
                        .clicked()
                    {
                        self.tab = Tab::Apps;
                        self.winget_import_dialog();
                    }
                });
                ui.add_space(12.0);
                ui.group(|ui| {
                    ui.set_width(224.0);
                    section_heading(ui, "System Tools", 15.0);
                    for (label, tool) in [
                        ("Control Panel", "control"),
                        ("Services", "services.msc"),
                        ("MSConfig", "msconfig.exe"),
                        ("Task Manager", "taskmgr"),
                        ("Programs & Features", "appwiz.cpl"),
                        ("Network Settings", "ncpa.cpl"),
                    ] {
                        if ui
                            .add_sized([200.0, 24.0], eframe::egui::Button::new(label))
                            .clicked()
                        {
                            launch_tool(tool);
                            self.status = format!("Opened {tool}");
                        }
                    }
                });
            });
    }
}
