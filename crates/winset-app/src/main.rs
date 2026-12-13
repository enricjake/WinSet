//! WinSet (Rust rewrite) — Windows Configuration Toolkit.
//!
//! Always runs elevated: on Windows, an unelevated start relaunches
//! via ShellExecute `runas` (no in-app confirmation; the Windows UAC
//! prompt itself still applies) with a sentinel loop-guard.
//!
//! `--probe` is a headless smoke mode used by CI: prints elevation
//! and OS theme, exercises a registry round-trip, parses the bundled
//! settings, then exits 0/1.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod data;
mod history;
mod history_view;
mod manual;
mod presets_view;
mod winget;
mod winget_view;
mod wizard;

use app::WinSetApp;
use winset_windows::{apps_use_light_theme, is_elevated, Hive};

fn run_probe() -> i32 {
    println!("elevated: {}", is_elevated());
    println!("apps_use_light_theme: {:?}", apps_use_light_theme());

    match winset_core::settings::load_settings(data::SETTINGS_JSON) {
        Ok(settings) => println!("settings: {} valid settings", settings.len()),
        Err(e) => {
            eprintln!("FAIL: settings parse: {e}");
            return 1;
        }
    }

    let subkey = r"Software\WinSet\RustPhase2Probe";
    let probe = (|| -> Result<(), Box<dyn std::error::Error>> {
        use winset_core::platform::RegistryBackend;
        use winset_core::settings::RegistryValue;
        use winset_windows::registry::WindowsRegistry;
        let backend = WindowsRegistry;
        backend.write_value(
            Hive::CurrentUser,
            subkey,
            "ProbeDword",
            &RegistryValue::DWord(42),
        )?;
        backend.write_value(
            Hive::CurrentUser,
            subkey,
            "ProbeSz",
            &RegistryValue::Sz("ok".into()),
        )?;
        let dword = backend.read_value(Hive::CurrentUser, subkey, "ProbeDword")?;
        let sz = backend.read_value(Hive::CurrentUser, subkey, "ProbeSz")?;
        if dword != Some(RegistryValue::DWord(42)) || sz != Some(RegistryValue::Sz("ok".into())) {
            return Err(format!("read-back mismatch: {dword:?} {sz:?}").into());
        }
        backend.delete_value(Hive::CurrentUser, subkey, "ProbeDword")?;
        backend.delete_value(Hive::CurrentUser, subkey, "ProbeSz")?;
        winset_windows::registry::delete_tree(Hive::CurrentUser, subkey).ok();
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

/// Prefer the native Segoe UI faces (regular/bold/italic + MDL2 icons)
/// so text matches other Windows apps; silently keeps egui's bundled
/// fallbacks when the files are unavailable.
fn load_segoe_fonts(definitions: &mut eframe::egui::FontDefinitions) {
    let fonts_dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("Fonts");
    let mut segoe_names: Vec<String> = Vec::new();
    for (key, file) in [
        ("segoe", "segoeui.ttf"),
        ("segoe-bold", "segoeuib.ttf"),
        ("segoe-semibold", "seguisb.ttf"),
        ("segoe-italic", "segoeuii.ttf"),
        ("segoe-icons", "SegoeIcons.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(fonts_dir.join(file)) {
            definitions.font_data.insert(
                key.to_string(),
                std::sync::Arc::new(eframe::egui::FontData::from_owned(bytes)),
            );
            segoe_names.push(key.to_string());
        }
    }
    if segoe_names.is_empty() {
        return;
    }
    let family = definitions
        .families
        .entry(eframe::egui::FontFamily::Proportional)
        .or_default();
    // Segoe faces first; egui's bundled fallbacks after for emoji and
    // any glyphs Segoe lacks.
    let mut merged = segoe_names;
    for name in family.iter() {
        if !merged.contains(name) {
            merged.push(name.clone());
        }
    }
    *family = merged;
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
                eprintln!("elevation relaunch failed ({code}); continuing unelevated");
            }
            Err(e) => eprintln!("elevation relaunch error: {e}; continuing unelevated"),
        }
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 750.0])
            .with_min_inner_size([900.0, 600.0])
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "WinSet",
        options,
        Box::new(|cc| {
            let mut definitions = eframe::egui::FontDefinitions::default();
            load_segoe_fonts(&mut definitions);
            cc.egui_ctx.set_fonts(definitions);
            Ok(Box::<WinSetApp>::new(WinSetApp::new(cc)))
        }),
    )
}
