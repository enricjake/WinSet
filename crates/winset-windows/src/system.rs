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
