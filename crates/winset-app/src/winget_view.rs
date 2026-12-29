//! Apps (Winget) tab: export backup, import with check/uncheck
//! selection dialog, latest versions by default.

use crate::app::{TaskMsg, WinSetApp, WingetImportPending};
use crate::winget::{load_export, load_installed_list, WingetRunner};
use std::collections::HashSet;
use std::path::PathBuf;

impl WinSetApp {
    pub fn apps_view(&mut self, ui: &mut eframe::egui::Ui) {
        crate::app::section_heading(ui, "Installed Apps (Winget)", 20.0);
        ui.label(
            "Back up every app installed through Winget (and the Microsoft Store) so a fresh Windows install can be restored with one import.",
        );
        match &self.winget_exe {
            Some(path) => {
                ui.label(format!("✓ winget found: {}", path.display()));
            }
            None => {
                ui.colored_label(
                    eframe::egui::Color32::RED,
                    "✗ winget not found — install 'App Installer' from the Microsoft Store to use app backup/restore.",
                );
            }
        }
        ui.add_space(10.0);

        let _ = crate::app::card_frame(
            ui.visuals().window_fill,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        )
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::app::section_heading(ui, "Backup Apps", 14.0);
            if ui
                .checkbox(
                    &mut self.winget_include_versions,
                    "Pin exact installed versions (--include-versions) — may not restore on newer Windows",
                )
                .changed()
            {
                let value = self.winget_include_versions;
                self.set_winget_include_versions(value);
            }
            if ui
                .add_sized(
                    [220.0, 24.0],
                    eframe::egui::Button::new("Export Installed Apps…"),
                )
                .clicked()
            {
                self.winget_export_action(ui.ctx());
            }
            ui.label(
                "Writes the winget export JSON you choose, plus installed_apps_with_ids.txt next to it.",
            );
        });
        ui.add_space(10.0);

        let _ = crate::app::card_frame(
            ui.visuals().window_fill,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        )
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::app::section_heading(ui, "Restore Apps", 14.0);
            if ui
                .checkbox(
                    &mut self.winget_use_pinned,
                    "Use pinned versions from the backup (default: install latest)",
                )
                .changed()
            {
                let value = self.winget_use_pinned;
                self.set_winget_use_pinned(value);
            }
            if ui
                .add_sized([220.0, 24.0], eframe::egui::Button::new("Import Apps…"))
                .clicked()
            {
                self.winget_import_action();
            }
            ui.label(
                "Accepts a winget export .json or an installed_apps_with_ids.txt list. You can check/uncheck which apps to install; a restore point is created first. Failures are written to winget_reinstall_log.txt beside the file.",
            );
        });
    }

    pub fn winget_export_dialog(&mut self, ctx: &eframe::egui::Context) {
        let Some(exe) = self.winget_exe.clone() else {
            self.status = "winget was not found. Install 'App Installer' from the Microsoft Store and try again.".into();
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save Winget Export")
            .set_file_name("winget_export.json")
            .add_filter("Winget export JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let include_versions = self.winget_include_versions;
        let ctx = ctx.clone();
        self.spawn_task(&ctx, move |tx| {
            let runner = WingetRunner::new(exe);
            let result = runner.export_apps(&path, include_versions);
            let _ = tx.send(TaskMsg::Progress(format!("Exporting… {}", result.message)));
            if result.success {
                format!(
                    "{} JSON: {} | List: {}",
                    result.message,
                    path.display(),
                    result
                        .text_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                )
            } else {
                result.message
            }
        });
    }

    pub fn winget_import_dialog(&mut self) {
        if self.winget_exe.is_none() {
            self.status = "winget was not found. Install 'App Installer' from the Microsoft Store and try again.".into();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Winget Apps")
            .add_filter("Winget export / app list", &["json", "txt"])
            .pick_file()
        else {
            return;
        };
        let suffix = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let packages = match suffix.as_str() {
            "json" => load_export(&path),
            "txt" => load_installed_list(&path),
            _ => {
                self.status = "Choose a .json winget export or a .txt app list.".into();
                return;
            }
        };
        match packages {
            Ok(packages) if !packages.is_empty() => {
                let selected: HashSet<usize> = (0..packages.len()).collect();
                self.winget_pending = Some(WingetImportPending {
                    path,
                    packages,
                    selected,
                });
            }
            Ok(_) => self.status = "No packages found in that file.".into(),
            Err(e) => self.status = format!("Could not read that file: {e}"),
        }
    }

    /// Check/uncheck selection window for a pending winget import.
    pub fn winget_selection_window(&mut self, ctx: &eframe::egui::Context) {
        let Some(mut pending) = self.winget_pending.take() else {
            return;
        };
        let mut keep_open = true;
        let mut window_open = true;
        let mut install_clicked = false;
        eframe::egui::Window::new(format!(
            "Import Apps: {}",
            pending
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        ))
        .open(&mut window_open)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.heading("Select Apps to Install");
            ui.label(format!(
                "{} of {} selected",
                pending.selected.len(),
                pending.packages.len()
            ));
            ui.horizontal(|ui| {
                if ui.button("Select All").clicked() {
                    pending.selected = (0..pending.packages.len()).collect();
                }
                if ui.button("Deselect All").clicked() {
                    pending.selected.clear();
                }
            });
            eframe::egui::ScrollArea::vertical()
                .max_height(340.0)
                .show(ui, |ui| {
                    // Group by source, preserving first-seen order.
                    let mut sources: Vec<Option<String>> = Vec::new();
                    for pkg in &pending.packages {
                        if !sources.contains(&pkg.source) {
                            sources.push(pkg.source.clone());
                        }
                    }
                    for source in sources {
                        let heading = match source.as_deref() {
                            Some("msstore") => "Microsoft Store (msstore)".to_string(),
                            Some(other) => format!("winget source: {other}"),
                            None => "No source".to_string(),
                        };
                        ui.label(heading);
                        for (idx, pkg) in pending.packages.iter().enumerate() {
                            if pkg.source != source {
                                continue;
                            }
                            if idx >= pending.packages.len() {
                                continue;
                            }
                            let mut checked = pending.selected.contains(&idx);
                            if ui.checkbox(&mut checked, &pkg.package_id).changed() {
                                if checked {
                                    pending.selected.insert(idx);
                                } else {
                                    pending.selected.remove(&idx);
                                }
                            }
                        }
                    }
                });
            if ui
                .checkbox(
                    &mut self.winget_use_pinned,
                    "Use pinned versions from the backup (default: latest)",
                )
                .changed()
            {
                let value = self.winget_use_pinned;
                self.set_winget_use_pinned(value);
            }
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    keep_open = false;
                }
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        if ui.button("Install Selected").clicked() {
                            if pending.selected.is_empty() {
                                self.status = "Check at least one app to install.".into();
                            } else {
                                install_clicked = true;
                            }
                        }
                    },
                );
            });
        });

        keep_open = keep_open && window_open;
        if install_clicked {
            self.start_winget_import(ctx, &pending);
        } else if keep_open {
            self.winget_pending = Some(pending);
        }
    }

    fn start_winget_import(&mut self, ctx: &eframe::egui::Context, pending: &WingetImportPending) {
        let Some(exe) = self.winget_exe.clone() else {
            return;
        };
        let path: PathBuf = pending.path.clone();
        let selected: Vec<crate::winget::WingetPackage> = pending
            .selected
            .iter()
            .filter_map(|&i| pending.packages.get(i).cloned())
            .collect();
        let ignore_versions = !self.winget_use_pinned;
        let count = selected.len();
        self.spawn_task(ctx, move |tx| {
            let mut progress = move |msg: String| {
                let _ = tx.send(TaskMsg::Progress(msg));
            };
            // Restore point first (mirrors Python GUI flow).
            let restored =
                winset_windows::system::create_restore_point("WinSet Before Winget Import")
                    .unwrap_or(false);
            if !restored {
                progress("Restore point not created; continuing.".into());
            }
            let runner = WingetRunner::new(exe);
            let result = runner.import_apps(&path, ignore_versions, Some(&selected), &mut progress);
            let mut message = format!("{} ({count} selected)", result.message);
            message.push_str(&format!(
                "\nInstalled: {}\nFailed: {}",
                result.succeeded.len(),
                result.failed.len()
            ));
            if let Some(log) = &result.log_path {
                message.push_str(&format!("\nLog: {}", log.display()));
            }
            message
        });
    }
}
