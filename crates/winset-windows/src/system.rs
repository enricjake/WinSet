//! System-level operations, ported from Python `BackupManager`:
//! Windows System Restore points via `Checkpoint-Computer`.

use crate::powershell::PowerShellRunner;
use std::time::Duration;
use winset_core::CoreResult;

/// Create a Windows System Restore point. Returns `Ok(false)` when
/// not running as administrator (mirrors Python `BackupManager`),
/// `Ok(true)` on success.
pub fn create_restore_point(description: &str) -> CoreResult<bool> {
    if !crate::is_elevated() {
        eprintln!("Cannot create restore point: Administrator privileges required.");
        return Ok(false);
    }
    // Double quotes are doubled so the description cannot break out
    // of the PowerShell string literal (injection prevention, as Python).
    let sanitized = description.replace('"', "\"\"");
    let script = format!(
        "Checkpoint-Computer -Description \"{sanitized}\" -RestorePointType \"MODIFY_SETTINGS\" -ErrorAction Stop"
    );
    PowerShellRunner::default().run_command(&script, Duration::from_secs(300))?;
    Ok(true)
}

/// Flags the window for the Windows 11 Mica backdrop
/// (`DWMSBT_MAINWINDOW`). Returns false on any failure (older
/// Windows, an OS without backdrop support, an invalid handle);
/// callers must fall back to opaque fills in that case.
pub fn enable_mica(hwnd: isize) -> bool {
    #[cfg(windows)]
    {
        if !is_windows_11_client() {
            return false;
        }
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
            DWM_SYSTEMBACKDROP_TYPE,
        };
        let backdrop = DWMSBT_MAINWINDOW;
        // SAFETY: `hwnd` is the process's own main window handle from
        // the GUI framework; the attribute value and buffer size match
        // the DWM API contract for DWMWA_SYSTEMBACKDROP_TYPE.
        let result = unsafe {
            DwmSetWindowAttribute(
                HWND(hwnd as *mut core::ffi::c_void),
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const DWM_SYSTEMBACKDROP_TYPE as *const core::ffi::c_void,
                std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
        };
        result.is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Mica needs the Windows 11 client DWM; on Server (or older builds)
/// the attribute call can succeed yet paint nothing, so gate on the
/// registry's InstallationType + build instead of trusting HRESULTs.
#[cfg(windows)]
fn is_windows_11_client() -> bool {
    use winset_core::platform::RegistryBackend;
    use winset_core::settings::{Hive, RegistryValue};
    let backend = crate::registry::WindowsRegistry;
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let installation = backend
        .read_value(Hive::LocalMachine, key, "InstallationType")
        .ok()
        .flatten();
    let build = backend
        .read_value(Hive::LocalMachine, key, "CurrentBuildNumber")
        .ok()
        .flatten();
    let is_client = matches!(installation, Some(RegistryValue::Sz(s)) if s == "Client");
    let build_ok = matches!(build, Some(RegistryValue::Sz(s)) if s.parse::<u32>().map(|b| b >= 22000).unwrap_or(false));
    is_client && build_ok
}
