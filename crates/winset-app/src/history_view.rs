//! History tab: change log with revert-selected-change.

use crate::app::WinSetApp;
use crate::history::HistoryStore;
use winset_core::platform::RegistryBackend;
use winset_core::settings::{Hive, RegistryValueType};
use winset_windows::registry::WindowsRegistry;

impl WinSetApp {
    pub fn history_view(&mut self, ui: &mut eframe::egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(eframe::egui::Label::new(
                eframe::egui::RichText::new("Change History")
                    .strong()
                    .size(18.0),
            ));
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    if ui
                        .add_sized([92.0, 24.0], eframe::egui::Button::new("Refresh"))
                        .clicked()
                    {
                        self.refresh_history();
                    }
                },
            );
        });
        // Reserve room for the separator + revert row (and the wrapped
        // confirmation row when pending); a full-height ScrollArea would
        // otherwise push them below the panel where they never paint.
        let reserve = if self.pending_revert.is_some() {
            118.0
        } else {
            56.0
        };
        let scroll_max = (ui.available_height() - reserve).max(120.0);
        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(scroll_max)
            .show(ui, |ui| {
                for row in self.history_rows.clone() {
                    let selected = self.selected_history == Some(row.id);
                    let marker = if row.reverted {
                        "↩ "
                    } else if !row.success {
                        "✗ "
                    } else {
                        ""
                    };
                    let text = format!(
                        "{marker}{} | {} | {} → {}",
                        row.timestamp,
                        row.setting_name,
                        row.old_value.as_deref().unwrap_or("N/A"),
                        row.new_value.as_deref().unwrap_or("N/A")
                    );
                    if ui.selectable_label(selected, text).clicked() {
                        self.selected_history = Some(row.id);
                    }
                }
                if self.history_rows.is_empty() {
                    ui.add_space(56.0);
                    ui.with_layout(
                        eframe::egui::Layout::top_down(eframe::egui::Align::Center),
                        |ui| {
                            ui.label(
                                eframe::egui::RichText::new("↺")
                                    .size(34.0)
                                    .color(crate::app::palette(self.dark, "muted")),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                eframe::egui::RichText::new("No changes recorded yet").strong(),
                            );
                            ui.label(
                                eframe::egui::RichText::new("Applied tweaks will appear here.")
                                    .color(crate::app::palette(self.dark, "muted")),
                            );
                        },
                    );
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add_sized(
                    [190.0, 24.0],
                    eframe::egui::Button::new("Revert Selected Change"),
                )
                .clicked()
            {
                match self.selected_history {
                    Some(id) => self.pending_revert = Some(id),
                    None => self.status = "Select a change from the list to revert.".into(),
                }
            }
            ui.label("History logging covers Manual-tab applies and batch applies.");
        });
        if let Some(id) = self.pending_revert {
            let name = self
                .history_rows
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.setting_name.clone())
                .unwrap_or_else(|| "this change".to_string());
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Revert '{name}'? This writes the previous value back, or deletes the value if it did not exist."
                ));
                if ui
                    .add_sized([110.0, 24.0], eframe::egui::Button::new("Confirm Revert"))
                    .clicked()
                {
                    self.revert_change(id);
                }
                if ui
                    .add_sized([72.0, 24.0], eframe::egui::Button::new("Cancel"))
                    .clicked()
                {
                    self.pending_revert = None;
                }
            });
        }
    }

    fn revert_change(&mut self, id: i64) {
        self.pending_revert = None;
        let Ok(store) = HistoryStore::open_default() else {
            self.status = "Could not open history database.".into();
            return;
        };
        let Ok(Some(row)) = store.get(id) else {
            self.status = "Could not retrieve that change.".into();
            return;
        };
        let Some(hive) = Hive::from_registry_name(&row.hive) else {
            self.status = format!("Unknown hive '{}'.", row.hive);
            return;
        };
        let backend = WindowsRegistry;
        let current = backend
            .read_value(hive, &row.key_path, &row.value_name)
            .ok()
            .flatten();

        // Rows written before the NULL convention stored absent values
        // as the literal text "N/A"; treat them as absent too.
        let restored_text = match row.old_value.as_deref() {
            None | Some("N/A") => None,
            Some(text) => Some(text.to_string()),
        };
        let outcome = match &restored_text {
            None => backend
                .delete_value(hive, &row.key_path, &row.value_name)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            Some(text) => {
                let Some(value_type) = RegistryValueType::from_registry_name(&row.value_type)
                else {
                    self.status = format!("Unknown value type '{}'.", row.value_type);
                    return;
                };
                winset_core::value_text::parse_value_text(value_type, text)
                    .map_err(|e| e.to_string())
                    .and_then(|value| {
                        backend
                            .write_value(hive, &row.key_path, &row.value_name, &value)
                            .map_err(|e| e.to_string())
                    })
            }
        };
        match outcome {
            Ok(()) => {
                let _ = store.mark_reverted(id);
                let before_text = winset_core::value_text::format_optional(&current);
                let _ = store.log_change(
                    &row.setting_id,
                    &row.setting_name,
                    hive,
                    &row.key_path,
                    &row.value_name,
                    &row.value_type,
                    before_text.as_deref(),
                    restored_text.as_deref(),
                    true,
                );
                let verb = if restored_text.is_some() {
                    "Restored"
                } else {
                    "Deleted"
                };
                self.status = format!("{verb} previous state of '{}'.", row.setting_name);
                self.reload_current_values_quiet();
                self.refresh_history();
            }
            Err(e) => self.status = format!("Revert failed: {e}"),
        }
    }

    fn reload_current_values_quiet(&mut self) {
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
    }
}
