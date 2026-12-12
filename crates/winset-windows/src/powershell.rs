//! Allow-listed PowerShell runner, ported from Python
//! `PowerShellHandler`: commands are validated by
//! `winset_core::validate` first, then executed via an
//! `-EncodedCommand` (UTF-16LE, base64) against the absolute
//! System32 PowerShell path — never through a shell string.
//!
//! Phase-2 fix vs Python: `disable_service` issues **two** commands
//! (Set-Service, then Stop-Service) instead of one semicolon-chained
//! command, which Python's own validator rejected (`;` is outside
//! its character allow-list — a latent bug in the Python app).

use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use winset_core::{CoreError, CoreResult};

pub const DEFAULT_POWERSHELL_PATH: &str =
    r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

#[derive(Debug, Clone)]
pub struct PowerShellRunner {
    exe: PathBuf,
}

impl Default for PowerShellRunner {
    fn default() -> Self {
        Self::new(DEFAULT_POWERSHELL_PATH)
    }
}

impl PowerShellRunner {
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self { exe: exe.into() }
    }

    /// Validate and run a PowerShell command, returning stdout
    /// (trimmed). Non-zero exit, spawn failure, or timeout is an error.
    pub fn run_command(&self, command: &str, timeout: Duration) -> CoreResult<String> {
        winset_core::validate::validate_powershell_command(command)?;
        let encoded = STANDARD.encode(
            command
                .encode_utf16()
                .flat_map(|u| u.to_le_bytes())
                .collect::<Vec<u8>>(),
        );
        let mut cmd = Command::new(&self.exe);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: keep the admin GUI free of console flashes.
            cmd.creation_flags(0x0800_0000);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| CoreError::Platform(format!("failed to launch PowerShell: {e}")))?;
        // Drain pipes on threads so large output cannot deadlock us.
        let mut stdout_pipe = child.stdout.take();
        let stdout_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stdout_pipe.take() {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });
        let mut stderr_pipe = child.stderr.take();
        let stderr_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stderr_pipe.take() {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });

        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(CoreError::Platform(format!(
                            "PowerShell command timed out after {}s",
                            timeout.as_secs()
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(e) => {
                    return Err(CoreError::Platform(format!(
                        "waiting on PowerShell failed: {e}"
                    )))
                }
            }
        };
        let stdout = stdout_thread.join().unwrap_or_default();
        let stderr = stderr_thread.join().unwrap_or_default();
        let stdout_text = String::from_utf8_lossy(&stdout).trim().to_string();
        if status.success() {
            Ok(stdout_text)
        } else {
            let detail = String::from_utf8_lossy(&stderr).trim().to_string();
            Err(CoreError::Platform(if detail.is_empty() {
                format!("PowerShell exited with status {status}")
            } else {
                detail
            }))
        }
    }

    /// Activate a power plan by GUID (Python `set_power_plan`).
    pub fn set_power_plan(&self, plan_guid: &str) -> CoreResult<()> {
        winset_core::validate::validate_power_plan_guid(plan_guid)?;
        self.run_command(
            &format!("powercfg /setactive {plan_guid}"),
            Duration::from_secs(30),
        )?;
        Ok(())
    }

    /// Currently active power plan GUID, if it can be determined.
    pub fn get_active_power_plan(&self) -> Option<String> {
        let output = self
            .run_command("powercfg /getactivescheme", Duration::from_secs(30))
            .ok()?;
        let start = output.find(|c: char| c.is_ascii_hexdigit() || c == '{')?;
        let token: String = output[start..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit() || *c == '-' || *c == '{' || *c == '}')
            .collect();
        let guid = token.trim_matches(|c| c == '{' || c == '}');
        winset_core::validate::validate_power_plan_guid(guid).ok()?;
        Some(guid.to_string())
    }

    /// Status string of a service ("Running", "Stopped", …).
    pub fn get_service_status(&self, service_name: &str) -> Option<String> {
        winset_core::validate::validate_service_name(service_name).ok()?;
        let escaped = service_name.replace('"', "\"\"");
        self.run_command(
            &format!("(Get-Service -Name \"{escaped}\").Status"),
            Duration::from_secs(30),
        )
        .ok()
    }

    /// Disable a service: two separate commands (see module docs
    /// for why this differs from the Python implementation).
    pub fn disable_service(&self, service_name: &str) -> CoreResult<()> {
        winset_core::validate::validate_service_name(service_name)?;
        let escaped = service_name.replace('"', "\"\"");
        self.run_command(
            &format!("Set-Service -Name \"{escaped}\" -StartupType Disabled"),
            Duration::from_secs(30),
        )?;
        self.run_command(
            &format!("Stop-Service -Name \"{escaped}\" -Force"),
            Duration::from_secs(30),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_runs_before_spawn() {
        let runner = PowerShellRunner::new("definitely-not-real-powershell.exe");
        // Invalid inputs must fail validation without spawning.
        assert!(runner.set_power_plan("not-a-guid").is_err());
        assert!(runner.disable_service("winlogon").is_err());
        assert!(runner.disable_service("bad;name").is_err());
        assert!(runner
            .run_command(
                "Remove-Item -Recurse -Force C:\\Temp",
                Duration::from_secs(1)
            )
            .is_err());
    }
}
