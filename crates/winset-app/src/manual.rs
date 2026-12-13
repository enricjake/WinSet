//! Manual Configuration tab: search + grouped expandable setting
//! rows with type-appropriate controls and per-row Apply.

use crate::app::{ApplyTarget, WinSetApp};
use serde_json::Value as JsonValue;
use std::collections::HashSet;
use winset_core::settings::{RegistryValue, RegistryValueType, Setting};
use winset_core::value_text::format_value;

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

/// Option key/label pairs for display. `settings.json` uses a few
/// shorthand references ("Same as above", "Same as lid close action")
/// instead of repeating the mapping, so resolve those against the
/// referenced setting (or the preceding one for "above").
fn display_options(setting: &Setting, all: &[Setting], index: usize) -> Vec<(String, String)> {
    let direct = setting
        .values
        .as_ref()
        .map(parse_options)
        .unwrap_or_default();
    if !direct.is_empty() {
        return direct;
    }
    let Some(text) = setting.values.as_ref().and_then(|v| v.as_str()) else {
        return direct;
    };
    let Some(reference) = text.trim().strip_prefix("Same as").map(str::trim) else {
        return direct;
    };
    if reference.eq_ignore_ascii_case("above") {
        return all[..index]
            .iter()
            .rev()
            .find_map(|s| s.values.as_ref().map(parse_options))
            .filter(|opts| !opts.is_empty())
            .unwrap_or_default();
    }
    let lower = reference.to_ascii_lowercase();
    let target = all
        .iter()
        .find(|s| s.value_name.eq_ignore_ascii_case(reference))
        .or_else(|| {
            all.iter()
                .find(|s| s.name.to_ascii_lowercase().contains(&lower))
        });
    target
        .and_then(|s| s.values.as_ref())
        .map(parse_options)
        .unwrap_or_default()
}

/// Labels embedded in descriptions like "(0 = Never)".
fn inline_options(setting: &Setting) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = setting.description.as_bytes();
    for start in 0..bytes.len() {
        if !bytes[start].is_ascii_digit() {
            continue;
        }
        let rest = &setting.description[start..];
        if let Some((key, tail)) = rest.split_once('=') {
            let key = key.trim();
            if !key.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let label = tail
                .trim()
                .trim_matches(|c: char| c == ')' || c == ',')
                .trim();
            if !label.is_empty() && label.chars().count() <= 40 && !label.contains(['(', ')', '='])
            {
                out.push((key.to_string(), label.to_string()));
            }
        }
    }
    out
}

/// Human-readable rendering of a setting's current value. The
/// stored/editable value stays the raw registry text (history and
/// profile round-trips depend on it); only this row display is
/// translated to the labels declared in `settings.json`.
fn human_value(
    setting: &Setting,
    current: &Option<RegistryValue>,
    all: &[Setting],
    index: usize,
) -> String {
    let Some(value) = current else {
        return "Not set".to_string();
    };
    let raw = format_value(value);
    let mut options = display_options(setting, all, index);
    if options.is_empty() {
        options = inline_options(setting);
    }
    if let Some((_, label)) = options
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(&raw))
    {
        return label.clone();
    }
    match value {
        RegistryValue::Binary(bytes) => {
            format!(
                "Binary ({} byte{})",
                bytes.len(),
                if bytes.len() == 1 { "" } else { "s" }
            )
        }
        RegistryValue::MultiSz(items) if items.is_empty() => "Empty list".to_string(),
        RegistryValue::Sz(s) | RegistryValue::ExpandSz(s) if s.is_empty() => "Empty".to_string(),
        RegistryValue::DWord(_) | RegistryValue::QWord(_) => {
            let unit = setting
                .range
                .as_ref()
                .and_then(|r| r.as_str())
                .and_then(|r| {
                    let open = r.find('(')?;
                    let close = r[open..].find(')')? + open;
                    Some(r[open + 1..close].trim().to_string())
                });
            match unit.as_deref() {
                Some("percentage") => format!("{raw}%"),
                Some("milliseconds") => format!("{raw} ms"),
                _ => raw,
            }
        }
        _ => raw,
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
        ui.allocate_ui_with_layout(
            eframe::egui::vec2(ui.available_width(), 32.0),
            eframe::egui::Layout::left_to_right(eframe::egui::Align::Center),
            |ui| {
                ui.add(eframe::egui::Label::new(
                    eframe::egui::RichText::new("Manual Configuration")
                        .strong()
                        .size(20.0),
                ));
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        // right-to-left: first added sits at the right edge.
                        let field_width = (ui.available_width() * 0.45).clamp(170.0, 360.0);
                        ui.add(
                            eframe::egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Search settings…")
                                .desired_width(field_width),
                        );
                        ui.label("Search:");
                        if ui
                            .add_sized([132.0, 28.0], eframe::egui::Button::new("Refresh values"))
                            .clicked()
                        {
                            self.reload_current_values();
                        }
                    },
                );
            },
        );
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
                    let _ = crate::app::card_frame(
                        ui.visuals().window_fill,
                        ui.visuals().widgets.noninteractive.bg_stroke.color,
                    )
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(eframe::egui::Label::new(
                            eframe::egui::RichText::new(category_name)
                                .strong()
                                .size(14.0),
                        ));
                        ui.add_space(4.0);
                        for &index in rows {
                            self.setting_row(ui, index, searching);
                        }
                    });
                    ui.add_space(10.0);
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
            ui.add(
                eframe::egui::Label::new(format!(
                    "{}  ·  Current: {}",
                    setting.name,
                    human_value(&setting, &current, &self.settings, index)
                ))
                .wrap(),
            );
        });
        if is_open {
            ui.indent(index, |ui| {
                if !setting.description.is_empty() {
                    ui.add(eframe::egui::Label::new(&setting.description).wrap());
                }
                self.setting_control(ui, index, &setting);
                if ui.button("Apply").clicked() {
                    match self.parse_edited_value(index, &setting) {
                        Ok(Some(value)) => self.apply_setting_now(index, value),
                        Ok(None) => {
                            self.status = "No value entered; nothing was applied.".to_string();
                        }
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
            Self::editable_value(&self.current.get(&index).cloned().unwrap_or(None))
        });
        let edit_width = (ui.available_width() * 0.65).clamp(200.0, 560.0);
        let response = ui.add(
            eframe::egui::TextEdit::singleline(text)
                .hint_text("N/A (value not set)")
                .desired_width(edit_width),
        );
        if response.changed() {
            self.edited.insert(index);
        }
    }

    fn parse_edited_value(
        &self,
        index: usize,
        setting: &Setting,
    ) -> Result<Option<RegistryValue>, String> {
        if let Some(choice) = self.choice.get(&index) {
            return parse_typed_text(setting.value_type, choice).map(Some);
        }
        if self.numeric.contains_key(&index) && setting.range.is_some() {
            let n = self.numeric[&index];
            return Ok(Some(match setting.value_type {
                RegistryValueType::DWord => RegistryValue::DWord(n as u32),
                RegistryValueType::QWord => RegistryValue::QWord(n as u64),
                _ => RegistryValue::Sz(n.to_string()),
            }));
        }
        let text = self.edit_text.get(&index).map(String::as_str).unwrap_or("");
        let absent = self.current.get(&index).cloned().flatten().is_none();
        if should_skip_absent_apply(text, absent, self.edited.contains(&index)) {
            return Ok(None);
        }
        parse_typed_text(setting.value_type, text).map(Some)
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
    winset_core::value_text::parse_value_text(ty, text).map_err(|e| e.to_string())
}

/// An absent value with an untouched empty field must not be written.
/// Any edit (even back to empty) makes the write intentional.
fn should_skip_absent_apply(text: &str, absent: bool, edited: bool) -> bool {
    text.is_empty() && absent && !edited
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_missing_value_is_not_applied() {
        assert!(should_skip_absent_apply("", true, false));
    }

    #[test]
    fn typing_or_existing_values_are_applied() {
        assert!(!should_skip_absent_apply("1", true, false));
        assert!(!should_skip_absent_apply("", false, false));
        assert!(!should_skip_absent_apply("", true, true));
    }

    fn test_setting(
        name: &str,
        description: &str,
        values: Option<JsonValue>,
        range: Option<JsonValue>,
    ) -> Setting {
        Setting {
            id: name.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            category: winset_core::settings::SettingCategory::System,
            category_name: "System".to_string(),
            hive: winset_core::settings::Hive::CurrentUser,
            key_path: "Software\\Test".to_string(),
            value_name: "Test".to_string(),
            value_type: RegistryValueType::DWord,
            values,
            range,
            example: None,
        }
    }

    #[test]
    fn human_value_uses_declared_labels() {
        let setting = test_setting(
            "App Theme",
            "",
            Some(JsonValue::String("1 = Light mode, 0 = Dark mode".into())),
            None,
        );
        assert_eq!(
            human_value(
                &setting,
                &Some(RegistryValue::DWord(1)),
                std::slice::from_ref(&setting),
                0
            ),
            "Light mode"
        );
        assert_eq!(
            human_value(
                &setting,
                &Some(RegistryValue::DWord(0)),
                std::slice::from_ref(&setting),
                0
            ),
            "Dark mode"
        );
        assert_eq!(
            human_value(&setting.clone(), &None, &[setting], 0),
            "Not set"
        );
    }

    #[test]
    fn human_value_resolves_same_as_references_and_guids() {
        let first = test_setting(
            "Combine Taskbar Buttons",
            "",
            Some(JsonValue::String(
                "0 = Always combine, 1 = Combine when full, 2 = Never combine".into(),
            )),
            None,
        );
        let mut first = first;
        first.value_name = "TaskbarGlomLevel".to_string();
        let second = test_setting(
            "Other Taskbar Buttons",
            "",
            Some(JsonValue::String("Same as TaskbarGlomLevel".into())),
            None,
        );
        let all = vec![first, second];
        assert_eq!(
            human_value(&all[1], &Some(RegistryValue::DWord(2)), &all, 1),
            "Never combine"
        );

        let above = test_setting(
            "Lid Close Action (On Battery)",
            "",
            Some(JsonValue::String("Same as above".into())),
            None,
        );
        let all = vec![
            test_setting(
                "Lid Close Action (Plugged In)",
                "",
                Some(JsonValue::String("0 = Do nothing, 1 = Sleep".into())),
                None,
            ),
            above,
        ];
        assert_eq!(
            human_value(&all[1], &Some(RegistryValue::DWord(1)), &all, 1),
            "Sleep"
        );
    }

    #[test]
    fn human_value_uses_inline_hints_units_and_readable_fallbacks() {
        let inline = test_setting(
            "Hibernate After",
            "Minutes before hibernation (0 = Never)",
            None,
            None,
        );
        assert_eq!(
            human_value(
                &inline.clone(),
                &Some(RegistryValue::DWord(0)),
                &[inline],
                0
            ),
            "Never"
        );

        let percentage = test_setting(
            "Brightness",
            "",
            None,
            Some(JsonValue::String("0 - 100 (percentage)".into())),
        );
        assert_eq!(
            human_value(
                &percentage.clone(),
                &Some(RegistryValue::DWord(75)),
                &[percentage],
                0
            ),
            "75%"
        );

        let binary = test_setting("Pinned Apps", "Complex binary", None, None);
        assert_eq!(
            human_value(
                &binary.clone(),
                &Some(RegistryValue::Binary(vec![1, 2, 3])),
                &[binary],
                0
            ),
            "Binary (3 bytes)"
        );
    }
}
