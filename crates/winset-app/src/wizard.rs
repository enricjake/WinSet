//! Two-step custom preset wizard: select settings, then configure
//! values; save to the user presets folder and/or apply immediately.

use crate::app::{ApplyTarget, WinSetApp};
use crate::manual::parse_typed_text;
use std::collections::BTreeMap;
use winset_core::profile::{Profile, ProfileSetting};
use winset_core::settings::RegistryValue;

impl WinSetApp {
    pub fn preset_wizard_window(&mut self, ctx: &eframe::egui::Context) {
        let Some(mut wizard) = self.wizard.take() else {
            return;
        };
        let mut keep_open = true;
        let mut window_open = true;
        let mut action: Option<WizardAction> = None;

        eframe::egui::Window::new("Create Custom Preset")
            .open(&mut window_open)
            .resizable(true)
            .default_width(680.0)
            .default_height(560.0)
            .show(ctx, |ui| {
                if !wizard.step2 {
                    ui.heading("Step 1: Select Settings");
                    ui.add(
                        eframe::egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Filter settings…"),
                    );
                    let query = self.search.trim().to_lowercase();
                    eframe::egui::ScrollArea::vertical()
                        .max_height(380.0)
                        .show(ui, |ui| {
                            for (idx, setting) in self.settings.iter().enumerate() {
                                if !query.is_empty()
                                    && !setting.name.to_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                let mut checked = wizard.selected.contains(&idx);
                                if ui.checkbox(&mut checked, &setting.name).changed() {
                                    if checked {
                                        wizard.selected.insert(idx);
                                    } else {
                                        wizard.selected.remove(&idx);
                                    }
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            keep_open = false;
                        }
                        ui.with_layout(
                            eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                            |ui| {
                                if ui.button("Next >").clicked() {
                                    if wizard.selected.is_empty() {
                                        // stay on step 1
                                    } else {
                                        for &idx in &wizard.selected {
                                            let current =
                                                self.current.get(&idx).cloned().unwrap_or(None);
                                            wizard
                                                .values
                                                .entry(idx)
                                                .or_insert_with(|| Self::editable_value(&current));
                                        }
                                        wizard.step2 = true;
                                    }
                                }
                            },
                        );
                    });
                } else {
                    ui.heading("Step 2: Configure Values");
                    ui.horizontal(|ui| {
                        ui.label("Preset name:");
                        ui.add(
                            eframe::egui::TextEdit::singleline(&mut wizard.name)
                                .hint_text("My Custom Preset"),
                        );
                    });
                    eframe::egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            let mut selected: Vec<usize> =
                                wizard.selected.iter().copied().collect();
                            selected.sort_unstable();
                            for idx in selected {
                                let setting = &self.settings[idx];
                                ui.group(|ui| {
                                    ui.label(&setting.name);
                                    let text = wizard.values.entry(idx).or_default();
                                    ui.add(eframe::egui::TextEdit::singleline(text));
                                });
                            }
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Back").clicked() {
                            wizard.step2 = false;
                        }
                        if ui.button("Cancel").clicked() {
                            keep_open = false;
                        }
                        ui.with_layout(
                            eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                            |ui| {
                                if ui.button("✅ Apply Settings").clicked() {
                                    action = Some(WizardAction::Apply);
                                }
                                if ui.button("💾 Save to File…").clicked() {
                                    action = Some(WizardAction::Save);
                                }
                            },
                        );
                    });
                }
            });

        keep_open = keep_open && window_open;
        match action {
            Some(WizardAction::Save) => {
                let saved = self.wizard_save(&wizard);
                self.status = saved;
                if keep_open {
                    self.wizard = Some(wizard);
                }
            }
            Some(WizardAction::Apply) => {
                if let Some(targets) = self.wizard_targets(&wizard) {
                    let label = if wizard.name.trim().is_empty() {
                        "Custom Preset".to_string()
                    } else {
                        wizard.name.trim().to_string()
                    };
                    self.spawn_apply_targets(ctx, label, targets);
                }
            }
            None => {
                if keep_open {
                    self.wizard = Some(wizard);
                }
            }
        }
    }

    fn wizard_targets(&mut self, wizard: &crate::app::WizardState) -> Option<Vec<ApplyTarget>> {
        let mut targets = Vec::new();
        for &idx in &wizard.selected {
            let setting = &self.settings[idx];
            let text = wizard.values.get(&idx).map(|s| s.as_str()).unwrap_or("");
            let absent = self.current.get(&idx).cloned().flatten().is_none();
            if text.is_empty() && absent {
                // Untouched missing value: leave it absent instead of
                // writing an empty string.
                continue;
            }
            match parse_typed_text(setting.value_type, text) {
                Ok(value) => targets.push(ApplyTarget {
                    id: setting.id.clone(),
                    name: setting.name.clone(),
                    hive: setting.hive,
                    key_path: setting.key_path.clone(),
                    value_name: setting.value_name.clone(),
                    value_type: setting.value_type,
                    value,
                }),
                Err(e) => {
                    self.status = format!("Invalid value for '{}': {e}", setting.name);
                    return None;
                }
            }
        }
        if targets.is_empty() {
            self.status = "No values entered; nothing was applied.".into();
            return None;
        }
        Some(targets)
    }

    fn wizard_save(&mut self, wizard: &crate::app::WizardState) -> String {
        let name = wizard.name.trim();
        if name.is_empty() {
            return "Enter a preset name first.".into();
        }
        if wizard.selected.is_empty() {
            return "Select at least one setting.".into();
        }
        let mut profile = Profile {
            name: name.to_string(),
            created: crate::history::chrono_now(),
            modified: crate::history::chrono_now(),
            version: "1.0".into(),
            windows_version: String::new(),
            description: String::new(),
            tags: Vec::new(),
            settings: BTreeMap::new(),
        };
        for &idx in &wizard.selected {
            let setting = &self.settings[idx];
            let text = wizard.values.get(&idx).map(|s| s.as_str()).unwrap_or("");
            let absent = self.current.get(&idx).cloned().flatten().is_none();
            if text.is_empty() && absent {
                continue;
            }
            let Ok(value) = parse_typed_text(setting.value_type, text) else {
                return format!("Invalid value for '{}'.", setting.name);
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
        if !crate::data::ensure_user_presets_dir() {
            return "Failed to create presets folder.".into();
        }
        if profile.settings.is_empty() {
            return "No values entered for the selected settings.".into();
        }
        let slug: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let path = crate::data::user_presets_dir().join(format!("{slug}.preset.json"));
        match std::fs::write(&path, profile.to_json_string()) {
            Ok(()) => {
                self.user_presets = crate::data::load_user_presets();
                // Silence unused warning path: RegistryValue used via to_json.
                let _: Option<RegistryValue> = None;
                format!("Preset saved to {}.", path.display())
            }
            Err(e) => format!("Failed to save preset: {e}"),
        }
    }
}

enum WizardAction {
    Save,
    Apply,
}
