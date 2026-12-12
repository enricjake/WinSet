//! Phase-0 spike for the WinSet Rust rewrite (see
//! `docs/RUST_REWRITE_PLAN.md` §7 Phase 0).
//!
//! Two things are being validated:
//! 1. egui can render the hardest screen — the 241-setting Manual tab
//!    with expandable rows and per-type controls — in light + dark.
//! 2. The `windows` crate platform layer works for real: elevation
//!    check/relaunch and a registry write/read/delete round-trip.
//!
//! Modes:
//! - (no args)  GUI spike. On Windows, relaunches elevated first.
//! - `--probe`  Headless: prints elevation + OS theme, exercises a
//!   registry round-trip and the settings parse, then exits 0/1.
//!   This is what CI runs on `windows-latest`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use winset_windows::{apps_use_light_theme, is_elevated, Hive};

const SETTINGS_JSON: &str = include_str!("../../../src/resources/settings.json");
const VERSION: &str = "0.0.1-alpha (spike)";

#[derive(Debug, Deserialize, Clone)]
struct Category {
    name: String,
    settings: Vec<Setting>,
}

#[derive(Debug, Deserialize, Clone)]
struct Setting {
    // One of the 241 settings has no name in the data file (Python
    // tolerates it); default to empty rather than failing the parse.
    #[serde(default)]
    name: String,
    #[serde(rename = "type", default)]
    ty: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    values: Option<String>,
    #[serde(default)]
    range: Option<serde_json::Value>,
    #[serde(default)]
    example: Option<String>,
}

fn load_settings() -> Vec<Category> {
    serde_json::from_str(SETTINGS_JSON).expect("bundled settings.json must parse")
}

/// Parse a Python-style options string like "0 = Centered, 2 = Stretched"
/// into (value-string, label) pairs.
fn parse_options(values: &str) -> Vec<(String, String)> {
    values
        .split(',')
        .filter_map(|part| {
            let (value, label) = part.split_once('=')?;
            Some((value.trim().to_string(), label.trim().to_string()))
        })
        .collect()
}

fn run_probe() -> i32 {
    println!("elevated: {}", is_elevated());
    println!("apps_use_light_theme: {:?}", apps_use_light_theme());

    let categories = load_settings();
    let total: usize = categories.iter().map(|c| c.settings.len()).sum();
    println!(
        "settings: {} categories, {} settings",
        categories.len(),
        total
    );
    if total == 0 {
        eprintln!("FAIL: no settings parsed");
        return 1;
    }

    // Registry round-trip under a scratch key (cleaned up afterwards).
    let subkey = r"Software\WinSet\RustSpikeProbe";
    let probe = (|| -> Result<(), Box<dyn std::error::Error>> {
        winset_windows::write_dword(Hive::CurrentUser, subkey, "Probe", 42)?;
        let read_back = winset_windows::read_dword(Hive::CurrentUser, subkey, "Probe")?;
        if read_back != Some(42) {
            return Err(format!("read-back mismatch: {read_back:?}").into());
        }
        winset_windows::delete_value(Hive::CurrentUser, subkey, "Probe")?;
        Ok(())
    })();
    match probe {
        Ok(()) => {
            println!("registry round-trip: OK");
            0
        }
        Err(e) => {
            eprintln!("FAIL: registry round-trip: {e}");
            1
        }
    }
}

fn visuals(dark: bool) -> eframe::egui::Visuals {
    let (bg, surface, accent, fg) = if dark {
        ("#0f1117", "#181b2a", "#4fc3f7", "#e8eaf0")
    } else {
        ("#f3f3f3", "#ffffff", "#0067c0", "#1b1b1f")
    };
    let to_color = |hex: &str| {
        let r = u8::from_str_radix(&hex[1..3], 16).unwrap();
        let g = u8::from_str_radix(&hex[3..5], 16).unwrap();
        let b = u8::from_str_radix(&hex[5..7], 16).unwrap();
        eframe::egui::Color32::from_rgb(r, g, b)
    };
    let mut visuals = if dark {
        eframe::egui::Visuals::dark()
    } else {
        eframe::egui::Visuals::light()
    };
    visuals.panel_fill = to_color(bg);
    visuals.window_fill = to_color(surface);
    visuals.override_text_color = Some(to_color(fg));
    visuals.selection.bg_fill = to_color(accent);
    visuals.hyperlink_color = to_color(accent);
    visuals
}

struct SpikeApp {
    dark: bool,
    categories: Vec<Category>,
    expanded: HashSet<usize>,
    search: String,
    // Per-setting edited values, keyed by flattened index.
    numeric: HashMap<usize, f64>,
    chosen: HashMap<usize, String>,
    texts: HashMap<usize, String>,
}

impl SpikeApp {
    fn new() -> Self {
        let dark = apps_use_light_theme().map(|light| !light).unwrap_or(true);
        Self {
            dark,
            categories: load_settings(),
            expanded: HashSet::new(),
            search: String::new(),
            numeric: HashMap::new(),
            chosen: HashMap::new(),
            texts: HashMap::new(),
        }
    }

    fn visible_indices(&self) -> HashSet<usize> {
        // Flattened indices matching the search (name/description).
        // Indices only — the UI borrows categories separately from the
        // mutable per-setting state (see the row loop in `ui`).
        let query = self.search.trim().to_lowercase();
        let mut out = HashSet::new();
        let mut index = 0usize;
        for category in &self.categories {
            for setting in &category.settings {
                let matches = query.is_empty()
                    || setting.name.to_lowercase().contains(&query)
                    || setting
                        .description
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&query);
                if matches {
                    out.insert(index);
                }
                index += 1;
            }
        }
        out
    }
}

impl eframe::App for SpikeApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        eframe::egui::Panel::top("header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("WinSet");
                ui.label(format!("v{VERSION}"));
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        let label = if self.dark {
                            "☀ Light mode"
                        } else {
                            "☾ Dark mode"
                        };
                        if ui.button(label).clicked() {
                            self.dark = !self.dark;
                            ui.ctx().set_visuals(visuals(self.dark));
                        }
                    },
                );
            });
        });

        eframe::egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("🔍 Search:");
                ui.add(
                    eframe::egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Filter 241 settings…")
                        .desired_width(320.0),
                );
            });
            ui.separator();

            let visible = self.visible_indices();
            let searching = !self.search.trim().is_empty();

            eframe::egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Clone each category's settings up front so the row
                    // loop can mutate per-setting UI state without
                    // holding a borrow into `self.categories`. (Spike:
                    // 241 small clones/frame is fine; the real app will
                    // split borrowed data from mutable state.)
                    let categories = self.categories.clone();
                    let mut index = 0usize;
                    for category in &categories {
                        let rows: Vec<(usize, Setting)> = category
                            .settings
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| visible.contains(&(index + i)))
                            .map(|(i, s)| (index + i, s.clone()))
                            .collect();
                        index += category.settings.len();
                        if rows.is_empty() {
                            continue;
                        }
                        ui.heading(&category.name);
                        for (flat_index, setting) in rows {
                            let is_open = searching || self.expanded.contains(&flat_index);
                            let toggle = if is_open { "▼" } else { "▶" };
                            let ty = setting.ty.as_deref().unwrap_or("info");
                            if ui
                                .button(format!("{toggle} {}  ·  {ty}", setting.name))
                                .clicked()
                            {
                                if self.expanded.contains(&flat_index) {
                                    self.expanded.remove(&flat_index);
                                } else {
                                    self.expanded.insert(flat_index);
                                }
                            }
                            if is_open {
                                ui.indent(flat_index, |ui| {
                                    if let Some(desc) = &setting.description {
                                        ui.label(desc);
                                    }
                                    row_control(ui, self, flat_index, &setting);
                                    if let Some(example) = &setting.example {
                                        ui.label(format!("Example: {example}"));
                                    }
                                });
                            }
                        }
                        ui.add_space(10.0);
                    }
                });
        });
    }
}

fn row_control(ui: &mut eframe::egui::Ui, app: &mut SpikeApp, index: usize, setting: &Setting) {
    // Range slider when the data declares one.
    if let Some(range) = &setting.range {
        if let (Some(min), Some(max)) = (
            range.get("min").and_then(|v| v.as_f64()),
            range.get("max").and_then(|v| v.as_f64()),
        ) {
            let value = app.numeric.entry(index).or_insert(min);
            ui.add(eframe::egui::Slider::new(value, min..=max).text(&setting.name));
            return;
        }
    }
    // Option buttons when the data declares "value = label, ...".
    if let Some(values) = &setting.values {
        let options = parse_options(values);
        if !options.is_empty() {
            ui.horizontal(|ui| {
                for (value, label) in &options {
                    let selected = app.chosen.get(&index).map(|v| v == value).unwrap_or(false);
                    if ui.selectable_label(selected, label).clicked() {
                        app.chosen.insert(index, value.clone());
                    }
                }
            });
            return;
        }
    }
    // Fallback text control.
    let text = app.texts.entry(index).or_default();
    ui.add(eframe::egui::TextEdit::singleline(text).hint_text("value"));
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--probe") {
        std::process::exit(run_probe());
    }

    #[cfg(windows)]
    if !is_elevated() && !args.iter().any(|a| a == winset_windows::ELEVATED_SENTINEL) {
        match winset_windows::relaunch_as_admin() {
            Ok(code) if code > 32 => return Ok(()), // elevated copy takes over
            Ok(code) => {
                eprintln!("elevation relaunch failed ({code}); continuing unelevated spike")
            }
            Err(e) => eprintln!("elevation relaunch error: {e}; continuing unelevated spike"),
        }
    }

    let dark = apps_use_light_theme().map(|light| !light).unwrap_or(true);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 750.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "WinSet — Rust spike",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(visuals(dark));
            Ok(Box::<SpikeApp>::default())
        }),
    )
}

impl Default for SpikeApp {
    fn default() -> Self {
        Self::new()
    }
}
