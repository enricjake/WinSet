//! Presets tab and profile import selection window.

use crate::app::{ApplyTarget, WinSetApp};
use crate::data;
use winset_core::preset::{hydrate_simple, Preset, PresetSetting};
use winset_core::settings::{Hive, RegistryValueType};

impl WinSetApp {
    pub fn presets_view(&mut self, ui: &mut eframe::egui::Ui) {
        ui.heading("Configuration Presets");
        ui.horizontal(|ui| {
            if ui.button("➕ Create Custom Preset").clicked() {
                self.wizard = Some(crate::app::WizardState {
                    name: String::new(),
                    step2: false,
                    selected: std::collections::HashSet::new(),
                    values: std::collections::HashMap::new(),
                });
            }
            if ui.button("[+] Create Presets Folder").clicked() {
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
            if ui.button("🔄 Refresh").clicked() {
                self.user_presets = data::load_user_presets();
            }
        });
        ui.label(
            "Custom presets are read from %USERPROFILE%\\Documents\\WinSet\\presets — drop .preset.json files there.",
        );
        ui.separator();

        let builtin = self.builtin_presets.clone();
        let user = self.user_presets.clone();
        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading("Standard Presets");
                self.preset_cards(ui, &builtin);
                if !user.is_empty() {
                    ui.add_space(14.0);
                    ui.heading("Custom Presets");
                    self.preset_cards(ui, &user);
                }
            });
    }

    fn preset_cards(&mut self, ui: &mut eframe::egui::Ui, presets: &[(String, Preset)]) {
        for chunk in presets.chunks(3) {
            ui.horizontal(|ui| {
                for (id, preset) in chunk {
                    let mut clicked = false;
                    ui.group(|ui| {
                        ui.set_min_width(220.0);
                        ui.heading(&preset.name);
                        ui.label(&preset.description);
                        clicked = ui.button("Apply Preset").clicked();
                    });
                    if clicked {
                        let targets = self.targets_from_preset(preset);
                        if targets.is_empty() {
                            self.status = format!("Preset '{id}' has no applicable settings.");
                        } else {
                            let ctx = ui.ctx().clone();
                            self.spawn_apply_targets(&ctx, preset.name.clone(), targets);
                        }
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
