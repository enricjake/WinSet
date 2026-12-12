//! History tab: change log with revert-selected-change.

use crate::app::WinSetApp;
use crate::history::HistoryStore;
use winset_core::platform::RegistryBackend;
use winset_core::settings::{Hive, RegistryValue, RegistryValueType};
use winset_windows::registry::WindowsRegistry;

impl WinSetApp {
    pub fn history_view(&mut self, ui: &mut eframe::egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Change History");
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    if ui.button("🔄 Refresh").clicked() {
                        self.refresh_history();
                    }
                },
            );
        });
        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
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
                    ui.label("No changes recorded yet. Applied tweaks will appear here.");
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("↩️ Revert Selected Change").clicked() {
                self.revert_selected_history();
            }
            ui.label("History logging covers Manual-tab applies and batch applies.");
        });
    }

    fn revert_selected_history(&mut self) {
        let Some(id) = self.selected_history else {
            self.status = "Select a change from the list to revert.".into();
            return;
        };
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
        let Some(value_type) = RegistryValueType::from_registry_name(&row.value_type) else {
            self.status = format!("Unknown value type '{}'.", row.value_type);
            return;
        };
        let old_text = row.old_value.as_deref().unwrap_or("N/A");
        if old_text == "N/A" {
            self.status = "Nothing to revert to (there was no previous value).".into();
            return;
        }
        let value = match parse_history_value(value_type, old_text) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Cannot revert: {e}");
                return;
            }
        };
        let backend = WindowsRegistry;
        match backend.write_value(hive, &row.key_path, &row.value_name, &value) {
            Ok(()) => {
                let _ = store.mark_reverted(id);
                self.status = format!("Reverted '{}'.", row.setting_name);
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
    }
}

fn parse_history_value(ty: RegistryValueType, text: &str) -> Result<RegistryValue, String> {
    match ty {
        RegistryValueType::DWord => text
            .trim()
            .parse::<u32>()
            .map(RegistryValue::DWord)
            .map_err(|_| format!("old DWORD value {text:?} is not a number")),
        RegistryValueType::QWord => text
            .trim()
            .parse::<u64>()
            .map(RegistryValue::QWord)
            .map_err(|_| format!("old QWORD value {text:?} is not a number")),
        RegistryValueType::Sz => Ok(RegistryValue::Sz(text.to_string())),
        RegistryValueType::ExpandSz => Ok(RegistryValue::ExpandSz(text.to_string())),
        RegistryValueType::MultiSz => Ok(RegistryValue::MultiSz(
            text.split("; ").map(str::to_string).collect(),
        )),
        RegistryValueType::Binary => {
            if text.len().is_multiple_of(2) && text.chars().all(|c| c.is_ascii_hexdigit()) {
                Ok(RegistryValue::Binary(
                    (0..text.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                        .collect(),
                ))
            } else {
                Ok(RegistryValue::Binary(text.as_bytes().to_vec()))
            }
        }
    }
}
