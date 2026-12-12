//! Manual Configuration tab: search + grouped expandable setting
//! rows with type-appropriate controls and per-row Apply.

use crate::app::{ApplyTarget, WinSetApp};
use serde_json::Value as JsonValue;
use std::collections::HashSet;
use winset_core::settings::{RegistryValue, RegistryValueType, Setting};

/// Parse the `values` field (string options or object map) into
/// (value-string, label) pairs, as the Python loader does.
pub fn parse_options(values: &JsonValue) -> Vec<(String, String)> {
    match values {
        JsonValue::String(s) => s
            .split(',')
            .filter_map(|pair| {
                let (k, v) = pair.trim().split_once('=')?;
                Some((k.trim().to_string(), v.trim().to_string()))
            })
            .collect(),
        JsonValue::Object(map) => map
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

/// Parse a human range string like "0 - 100 (percentage)" into bounds.
pub fn parse_range_bounds(range: &JsonValue) -> Option<(f64, f64)> {
    let text = range.as_str()?;
    let mut nums = text
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok());
    let min = nums.next()?;
    let max = nums.next()?;
    Some((min, max))
}

impl WinSetApp {
    pub fn manual_view(&mut self, ui: &mut eframe::egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Manual Configuration");
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    ui.label("🔍 Search:");
                    ui.add(
                        eframe::egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Search settings…")
                            .desired_width(260.0),
                    );
                    if ui.button("🔄 Refresh values").clicked() {
                        self.reload_current_values();
                    }
                },
            );
        });
        ui.separator();

        let query = self.search.trim().to_lowercase();
        let searching = !query.is_empty();

        // Group consecutive settings by their display category.
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, setting) in self.settings.iter().enumerate() {
            let matches = !searching
                || setting.name.to_lowercase().contains(&query)
                || setting.description.to_lowercase().contains(&query);
            if !matches {
                continue;
            }
            match groups.last_mut() {
                Some((name, rows)) if *name == setting.category_name => rows.push(i),
                _ => groups.push((setting.category_name.clone(), vec![i])),
            }
        }

        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (category_name, rows) in &groups {
                    ui.heading(category_name);
                    ui.separator();
                    for &index in rows {
                        self.setting_row(ui, index, searching);
                    }
                    ui.add_space(8.0);
                }
                if groups.is_empty() {
                    ui.label("No settings match your search.");
                }
            });
    }

    fn setting_row(&mut self, ui: &mut eframe::egui::Ui, index: usize, searching: bool) {
        let setting = self.settings[index].clone();
        let is_open = searching || self.expanded.contains(&index);
        let current = self.current.get(&index).cloned().unwrap_or(None);
        let toggle = if is_open { "▼" } else { "▶" };
        ui.horizontal(|ui| {
            if ui.button(toggle).clicked() {
                if self.expanded.contains(&index) {
                    self.expanded.remove(&index);
                } else {
                    self.expanded.insert(index);
                }
            }
            ui.label(format!(
                "{}  ·  Current: {}",
                setting.name,
                Self::display_value(&current)
            ));
        });
        if is_open {
            ui.indent(index, |ui| {
                if !setting.description.is_empty() {
                    ui.label(&setting.description);
                }
                self.setting_control(ui, index, &setting);
                if ui.button("Apply").clicked() {
                    match self.parse_edited_value(index, &setting) {
                        Ok(value) => self.apply_setting_now(index, value),
                        Err(e) => self.status = format!("Invalid value: {e}"),
                    }
                }
            });
        }
    }

    fn setting_control(&mut self, ui: &mut eframe::egui::Ui, index: usize, setting: &Setting) {
        // Enumerated options → selectable buttons.
        if let Some(values) = &setting.values {
            let options = parse_options(values);
            if !options.is_empty() {
                let current_choice = self
                    .choice
                    .get(&index)
                    .cloned()
                    .or_else(
                        || match &self.current.get(&index).cloned().unwrap_or(None) {
                            Some(RegistryValue::DWord(n)) => Some(n.to_string()),
                            Some(RegistryValue::Sz(s)) => Some(s.clone()),
                            _ => None,
                        },
                    )
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    for (value, label) in &options {
                        if ui
                            .selectable_label(current_choice == *value, label)
                            .clicked()
                        {
                            self.choice.insert(index, value.clone());
                        }
                    }
                });
                return;
            }
        }
        // Range → slider (numeric types only).
        if let Some(range) = &setting.range {
            if let Some((min, max)) = parse_range_bounds(range) {
                let current_num = match self.current.get(&index).cloned().unwrap_or(None) {
                    Some(RegistryValue::DWord(n)) => n as f64,
                    Some(RegistryValue::QWord(n)) => n as f64,
                    _ => min,
                };
                let value = self.numeric.entry(index).or_insert(current_num);
                ui.add(eframe::egui::Slider::new(value, min..=max).text(&setting.name));
                return;
            }
        }
        // Text fallback (also used for numeric when no range/options).
        let text = self.edit_text.entry(index).or_insert_with(|| {
            Self::display_value(&self.current.get(&index).cloned().unwrap_or(None))
        });
        ui.add(eframe::egui::TextEdit::singleline(text).hint_text("value"));
    }

    fn parse_edited_value(&self, index: usize, setting: &Setting) -> Result<RegistryValue, String> {
        if let Some(choice) = self.choice.get(&index) {
            return parse_typed_text(setting.value_type, choice);
        }
        if self.numeric.contains_key(&index) && setting.range.is_some() {
            let n = self.numeric[&index];
            return Ok(match setting.value_type {
                RegistryValueType::DWord => RegistryValue::DWord(n as u32),
                RegistryValueType::QWord => RegistryValue::QWord(n as u64),
                _ => RegistryValue::Sz(n.to_string()),
            });
        }
        let text = self.edit_text.get(&index).map(|s| s.as_str()).unwrap_or("");
        parse_typed_text(setting.value_type, text)
    }

    /// Targets for applying a whole profile/preset selection.
    pub fn targets_from_profile(
        profile: &winset_core::profile::Profile,
        selected: &HashSet<String>,
    ) -> Vec<ApplyTarget> {
        let mut out = Vec::new();
        for (sid, ps) in &profile.settings {
            if !selected.contains(sid) {
                continue;
            }
            let Ok(Some(value)) = ps.decoded_value() else {
                continue;
            };
            let Some(hive) = winset_core::settings::Hive::from_registry_name(&ps.hive) else {
                continue;
            };
            let Some(value_type) = RegistryValueType::from_registry_name(&ps.value_type) else {
                continue;
            };
            out.push(ApplyTarget {
                id: sid.clone(),
                name: ps.name.clone(),
                hive,
                key_path: ps.key_path.clone(),
                value_name: ps.value_name.clone(),
                value_type,
                value,
            });
        }
        out
    }
}

/// Parse a text edit into a typed registry value.
pub fn parse_typed_text(ty: RegistryValueType, text: &str) -> Result<RegistryValue, String> {
    Ok(match ty {
        RegistryValueType::Sz => RegistryValue::Sz(text.to_string()),
        RegistryValueType::ExpandSz => RegistryValue::ExpandSz(text.to_string()),
        RegistryValueType::DWord => RegistryValue::DWord(
            text.trim()
                .parse::<u32>()
                .map_err(|_| format!("not a valid REG_DWORD: {text:?}"))?,
        ),
        RegistryValueType::QWord => RegistryValue::QWord(
            text.trim()
                .parse::<u64>()
                .map_err(|_| format!("not a valid REG_QWORD: {text:?}"))?,
        ),
        RegistryValueType::MultiSz => RegistryValue::MultiSz(
            text.split(';')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        ),
        RegistryValueType::Binary => {
            let hex: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if hex.is_empty() {
                RegistryValue::Binary(Vec::new())
            } else if hex.len().is_multiple_of(2) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                let bytes = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect();
                RegistryValue::Binary(bytes)
            } else {
                RegistryValue::Binary(text.as_bytes().to_vec())
            }
        }
    })
}
