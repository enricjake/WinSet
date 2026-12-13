//! Presets tab and profile import selection window.

use crate::app::{ApplyTarget, WinSetApp};
use crate::data;
use winset_core::preset::{hydrate_simple, Preset, PresetSetting};
use winset_core::settings::{Hive, RegistryValueType};

impl WinSetApp {
    pub fn presets_view(&mut self, ui: &mut eframe::egui::Ui) {
        crate::app::section_heading(ui, "Configuration Presets", 18.0);
        ui.horizontal(|ui| {
            if ui
                .add_sized(
                    [176.0, 24.0],
                    eframe::egui::Button::new("Create Custom Preset"),
                )
                .clicked()
            {
                self.wizard = Some(crate::app::WizardState {
                    name: String::new(),
                    step2: false,
                    selected: std::collections::HashSet::new(),
                    values: std::collections::HashMap::new(),
                });
            }
            if ui
                .add_sized(
                    [172.0, 24.0],
                    eframe::egui::Button::new("Create Presets Folder"),
                )
                .clicked()
            {
                if data::ensure_user_presets_dir() {
                    crate::app::open_with_default_app(&data::user_presets_dir());
                    self.user_presets = data::load_user_presets();
                    self.status = format!(
                        "Presets folder opened: {}",
                        data::user_presets_dir().display()
                    );
                } else {
                    self.status = "Failed to create presets folder.".into();
                }
            }
            if ui
                .add_sized([92.0, 24.0], eframe::egui::Button::new("Refresh"))
                .clicked()
            {
                self.user_presets = data::load_user_presets();
            }
        });
        ui.label(
            "Custom presets are read from %USERPROFILE%\\Documents\\WinSet\\presets — drop .preset.json files there.",
        );
        ui.separator();

        let builtin = self.builtin_presets.clone();
        let user = self.user_presets.clone();
        // Uniform card metrics across every row and section: reserve
        // the tallest estimated name/description height for all cards
        // (shorter text just leaves negative space), and always lay
        // out the same column count so cards keep the same width.
        let spacing = ui.spacing().item_spacing.x;
        let available = ui.available_width().max(240.0);
        let columns = (((available + spacing) / (240.0 + spacing)).floor() as usize).clamp(1, 3);
        let card_width = available / columns as f32;
        let est_lines = |text: &str, px_per_char: f32, max: usize| {
            let chars = (card_width / px_per_char).floor().max(12.0);
            ((text.chars().count() as f32 / chars).ceil() as usize).clamp(1, max)
        };
        let name_lines = builtin
            .iter()
            .chain(user.iter())
            .map(|(_, p)| est_lines(&p.name, 9.0, 2))
            .max()
            .unwrap_or(1);
        let desc_lines = builtin
            .iter()
            .chain(user.iter())
            .map(|(_, p)| est_lines(&p.description, 7.0, 5))
            .max()
            .unwrap_or(1);
        let name_height = (name_lines as f32 * 22.0).max(28.0);
        let desc_height = desc_lines as f32 * 17.0;
        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                crate::app::section_heading(ui, "Standard Presets", 15.0);
                self.preset_cards(ui, &builtin, name_height, desc_height, columns);
                if !user.is_empty() {
                    ui.add_space(14.0);
                    crate::app::section_heading(ui, "Custom Presets", 15.0);
                    self.preset_cards(ui, &user, name_height, desc_height, columns);
                }
            });
    }

    fn preset_cards(
        &mut self,
        ui: &mut eframe::egui::Ui,
        presets: &[(String, Preset)],
        name_height: f32,
        desc_height: f32,
        columns: usize,
    ) {
        for chunk in presets.chunks(columns) {
            let card_fill = ui.visuals().window_fill;
            let border_color = crate::app::palette(self.dark, "border");
            let accent_color = crate::app::palette(self.dark, "accent");
            let (grad_from, grad_to) = if self.dark {
                (
                    crate::app::palette(self.dark, "accent"),
                    crate::app::lerp_color(
                        crate::app::palette(self.dark, "accent_active"),
                        crate::app::palette(self.dark, "accent"),
                        0.35,
                    ),
                )
            } else {
                (
                    crate::app::lerp_color(
                        crate::app::palette(self.dark, "accent"),
                        eframe::egui::Color32::WHITE,
                        0.12,
                    ),
                    crate::app::palette(self.dark, "accent_pressed"),
                )
            };
            // Always render the full column count (empty cells stay
            // blank) so every card has the same width.
            ui.columns(columns, |cols| {
                for (idx, column) in cols.iter_mut().enumerate() {
                    let Some((id, preset)) = chunk.get(idx) else {
                        continue;
                    };
                    let stroke_color = if self.hovered_cards.contains(id) {
                        accent_color
                    } else {
                        border_color
                    };
                    let frame = eframe::egui::Frame::new()
                        .fill(card_fill)
                        .stroke(eframe::egui::Stroke::new(1.0, stroke_color))
                        .corner_radius(eframe::egui::CornerRadius::same(8))
                        .inner_margin(10);
                    let inner = frame.show(column, |ui| {
                        ui.set_width(ui.available_width());
                        ui.allocate_ui_with_layout(
                            eframe::egui::vec2(ui.available_width(), name_height),
                            eframe::egui::Layout::top_down(eframe::egui::Align::LEFT),
                            |ui| {
                                ui.horizontal(|ui| {
                                    let (avatar, _) = ui.allocate_exact_size(
                                        eframe::egui::vec2(26.0, 26.0),
                                        eframe::egui::Sense::hover(),
                                    );
                                    crate::app::paint_gradient_rect(
                                        ui.painter(),
                                        avatar,
                                        13.0,
                                        grad_from,
                                        grad_to,
                                    );
                                    let initial = preset
                                        .name
                                        .chars()
                                        .next()
                                        .map(|c| c.to_uppercase().collect::<String>())
                                        .unwrap_or_default();
                                    ui.painter().text(
                                        avatar.center(),
                                        eframe::egui::Align2::CENTER_CENTER,
                                        initial,
                                        eframe::egui::FontId::proportional(13.0),
                                        crate::app::palette(self.dark, "accent_fg"),
                                    );
                                    ui.add(
                                        eframe::egui::Label::new(
                                            eframe::egui::RichText::new(&preset.name)
                                                .strong()
                                                .size(16.0),
                                        )
                                        .wrap(),
                                    );
                                });
                            },
                        );
                        ui.allocate_ui_with_layout(
                            eframe::egui::vec2(ui.available_width(), desc_height),
                            eframe::egui::Layout::top_down(eframe::egui::Align::LEFT),
                            |ui| {
                                ui.add(eframe::egui::Label::new(&preset.description).wrap());
                            },
                        );
                        if ui
                            .add(crate::app::GradientButton::new(
                                "Apply Preset",
                                eframe::egui::vec2(ui.available_width(), 26.0),
                                grad_from,
                                grad_to,
                                crate::app::palette(self.dark, "accent_fg"),
                            ))
                            .clicked()
                        {
                            let targets = self.targets_from_preset(preset);
                            if targets.is_empty() {
                                self.status = format!("Preset '{id}' has no applicable settings.");
                            } else {
                                let ctx = ui.ctx().clone();
                                self.spawn_apply_targets(&ctx, preset.name.clone(), targets);
                            }
                        }
                    });
                    if inner.response.hovered() {
                        self.hovered_cards.insert(id.clone());
                    } else {
                        self.hovered_cards.remove(id);
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    fn targets_from_preset(&self, preset: &Preset) -> Vec<ApplyTarget> {
        let mut targets = Vec::new();
        for (key, entry) in &preset.settings {
            if let PresetSetting::Rich(ps) = entry {
                if let Ok(Some(value)) = ps.decoded_value() {
                    if let (Some(hive), Some(value_type)) = (
                        Hive::from_registry_name(&ps.hive),
                        RegistryValueType::from_registry_name(&ps.value_type),
                    ) {
                        targets.push(ApplyTarget {
                            id: key.clone(),
                            name: ps.name.clone(),
                            hive,
                            key_path: ps.key_path.clone(),
                            value_name: ps.value_name.clone(),
                            value_type,
                            value,
                        });
                    }
                }
            }
        }
        for resolved in hydrate_simple(&preset.settings, &self.settings) {
            if let Ok(Some(value)) = resolved.decoded_value() {
                targets.push(ApplyTarget {
                    id: resolved.setting.id.clone(),
                    name: resolved.setting.name.clone(),
                    hive: resolved.setting.hive,
                    key_path: resolved.setting.key_path.clone(),
                    value_name: resolved.setting.value_name.clone(),
                    value_type: resolved.setting.value_type,
                    value,
                });
            }
        }
        targets
    }

    /// Profile import selection window (opened from Import Settings).
    pub fn profile_import_window(&mut self, ctx: &eframe::egui::Context) {
        let Some(mut state) = self.profile_import.take() else {
            return;
        };
        let mut keep_open = true;
        let mut window_open = true;
        let mut apply_clicked = false;
        eframe::egui::Window::new(format!("Import: {}", state.profile.name))
            .open(&mut window_open)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(format!("File: {}", state.path.display()));
                ui.horizontal(|ui| {
                    if ui.button("Select All").clicked() {
                        state.selected = state.profile.settings.keys().cloned().collect();
                    }
                    if ui.button("Deselect All").clicked() {
                        state.selected.clear();
                    }
                });
                eframe::egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (sid, setting) in &state.profile.settings {
                            let mut checked = state.selected.contains(sid);
                            if ui.checkbox(&mut checked, &setting.name).changed() {
                                if checked {
                                    state.selected.insert(sid.clone());
                                } else {
                                    state.selected.remove(sid);
                                }
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                    if ui.button("Confirm Import").clicked() {
                        if state.selected.is_empty() {
                            ui.label("Select at least one setting.");
                        } else {
                            apply_clicked = true;
                        }
                    }
                });
            });
        keep_open = keep_open && window_open;
        if apply_clicked {
            let targets = Self::targets_from_profile(&state.profile, &state.selected);
            self.spawn_apply_targets(ctx, state.profile.name.clone(), targets);
        } else if keep_open {
            self.profile_import = Some(state);
        }
    }
}
