//! Input validation ported 1:1 from the Python handlers
//! (`registry_handler.py`, `powershell_handler.py`). Patterns and
//! limits are deliberate security controls — change them only with
//! tests on both sides.

use crate::{CoreError, CoreResult};
use regex::RegexBuilder;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Compile-once cache for the static validation patterns.
/// Patterns are `&'static str`, so each distinct pattern is leaked
/// exactly once and shared for the process lifetime.
fn regex(pattern: &'static str, case_insensitive: bool) -> &'static regex::Regex {
    static CACHE: OnceLock<Mutex<HashMap<(&'static str, bool), &'static regex::Regex>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().expect("regex cache poisoned");
    guard.entry((pattern, case_insensitive)).or_insert_with(|| {
        Box::leak(Box::new(
            RegexBuilder::new(pattern)
                .case_insensitive(case_insensitive)
                .build()
                .expect("static validation pattern must compile"),
        ))
    })
}

fn validation_error(message: impl Into<String>) -> CoreError {
    CoreError::Validation(message.into())
}

/// Registry paths WinSet must never touch (case-insensitive).
const BLOCKED_PATHS: &[&str] = &[
    r"\\Security\\",
    r"\\SAM\\",
    r"\\System\\CurrentControlSet\\Control\\SecurePipeServers",
    r"\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\\SpecialAccounts",
];

pub fn validate_registry_key_path(key_path: &str) -> CoreResult<()> {
    if key_path.chars().count() > 512 {
        return Err(validation_error(format!(
            "Key path too long: {} chars (max 512)",
            key_path.chars().count()
        )));
    }
    if key_path.contains("..") {
        return Err(validation_error(format!(
            "Key path contains path traversal: {key_path}"
        )));
    }
    if key_path.starts_with("\\\\") {
        return Err(validation_error(format!(
            "Key path starts with network path: {key_path}"
        )));
    }
    for blocked in BLOCKED_PATHS.iter().copied() {
        if regex(blocked, true).is_match(key_path) {
            return Err(validation_error(format!(
                "Access to blocked registry path: {key_path}"
            )));
        }
    }
    let allowed = regex(r"^[a-zA-Z0-9\\\-_.{} ]+$", false);
    if !allowed.is_match(key_path) {
        return Err(validation_error(format!(
            "Invalid characters in key path: {key_path}"
        )));
    }
    Ok(())
}

pub fn validate_value_name(value_name: &str) -> CoreResult<()> {
    if value_name.chars().count() > 255 {
        return Err(validation_error(format!(
            "Value name too long: {} chars (max 255)",
            value_name.chars().count()
        )));
    }
    if value_name.starts_with('.') {
        return Err(validation_error(format!(
            "Value name starts with dot: {value_name}"
        )));
    }
    Ok(())
}

pub const MAX_COMMAND_LENGTH: usize = 1000;

const DANGEROUS_PATTERNS: &[&str] = &[
    r"Remove-Item.*-Recurse",
    r"rm\s+-rf\s+",
    r"del\s+/[fsq]",
    r"format\s+[a-z]:",
    r"net\s+user\s+/add",
    r"net\s+localgroup\s+administrators\s+/add",
    r"Stop-Computer",
    r"Restart-Computer",
    r"Clear-EventLog",
    r"Set-Service.*-StartupType\s+Disabled.*Stop-Service",
    r"Get-WmiObject\s+-Class\s+Win32_Product",
];

const SET_SERVICE_WHITELIST_PATTERN: &str = r"Set-Service.*-StartupType\s+Disabled.*Stop-Service";

pub fn validate_powershell_command(command: &str) -> CoreResult<()> {
    if command.chars().count() > MAX_COMMAND_LENGTH {
        return Err(validation_error(format!(
            "Command too long: {} chars (max {MAX_COMMAND_LENGTH})",
            command.chars().count()
        )));
    }
    if command.is_empty() {
        return Err(validation_error("Empty command"));
    }
    for pattern in DANGEROUS_PATTERNS.iter().copied() {
        if regex(pattern, true).is_match(command) {
            if pattern == SET_SERVICE_WHITELIST_PATTERN
                && command.starts_with("Set-Service")
                && command.contains("Stop-Service")
            {
                continue;
            }
            return Err(validation_error(format!(
                "Dangerous command detected: {pattern}"
            )));
        }
    }
    let allowed = regex(r#"^[\w\s\-\{\}\[\]\(\)\.\/\\:\=\'\"\#\*\?\!]+$"#, false);
    if allowed.is_match(command) {
        return Ok(());
    }
    let allowed_with_comma = regex(r#"^[\w\s\-\{\}\[\]\(\)\.\/\\:\=\'\"\#\*\?\!\,]+$"#, false);
    if allowed_with_comma.is_match(command) {
        return Ok(());
    }
    Err(validation_error("Command contains invalid characters"))
}

const CRITICAL_SERVICES: &[&str] = &[
    "winlogon", "services", "lsass", "svchost", "wininit", "csrss", "smss", "system", "registry",
];

pub fn validate_service_name(service_name: &str) -> CoreResult<()> {
    let pattern = regex(r"^[\w\s\.-]+$", false);
    if !pattern.is_match(service_name) {
        return Err(validation_error(
            "Invalid Service Name - use only letters, numbers, spaces, dots, and dashes",
        ));
    }
    if service_name.chars().count() > 100 {
        return Err(validation_error(
            "Service name too long (max 100 characters)",
        ));
    }
    if CRITICAL_SERVICES
        .iter()
        .any(|critical| service_name.eq_ignore_ascii_case(critical))
    {
        return Err(validation_error(format!(
            "Cannot disable critical system service: {service_name}"
        )));
    }
    Ok(())
}

pub fn validate_power_plan_guid(plan_guid: &str) -> CoreResult<()> {
    // Python used re.IGNORECASE.
    let pattern = regex(
        r"^\{?[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\}?$",
        true,
    );
    if !pattern.is_match(plan_guid) {
        return Err(validation_error("Invalid Power Plan GUID format"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_path_rules_match_python() {
        assert!(validate_registry_key_path(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"
        )
        .is_ok());
        assert!(validate_registry_key_path(r"Control Panel\Desktop").is_ok());
        // GUID-brace paths allowed ({ } in the char class).
        assert!(validate_registry_key_path(
            r"Software\Plans\{381b4222-f694-41f0-9a31-000000000000}"
        )
        .is_ok());

        assert!(validate_registry_key_path(&"A".repeat(513)).is_err());
        assert!(validate_registry_key_path(r"Software\..\SAM").is_err());
        assert!(validate_registry_key_path(r"\\server\share").is_err());
        assert!(validate_registry_key_path(r"Software\SAM\{PSProvider}").is_err());
        assert!(validate_registry_key_path(r"Software\Bad;Path").is_err());
        assert!(validate_registry_key_path("Software\\Path'Quote").is_err());
    }

    #[test]
    fn value_name_rules_match_python() {
        assert!(validate_value_name("Hidden").is_ok());
        assert!(validate_value_name("").is_ok());
        assert!(validate_value_name(".hidden").is_err());
        assert!(validate_value_name(&"x".repeat(256)).is_err());
    }

    #[test]
    fn powershell_rules_match_python() {
        assert!(validate_powershell_command("powercfg /getactivescheme").is_ok());
        assert!(validate_powershell_command("(Get-Service -Name \"Spooler\").Status").is_ok());
        // Python parity (verified against Python's validator): its own
        // disable_service() command is rejected because ';' is outside
        // the char allow-list — a latent Python bug. Phase 2 fixes this
        // properly by issuing two separate commands instead of one
        // semicolon-chained command. Until then, core stays faithful.
        let disable = "Set-Service -Name \"Spooler\" -StartupType Disabled; Stop-Service -Name \"Spooler\" -Force";
        assert!(validate_powershell_command(disable).is_err());
        assert!(validate_powershell_command("Remove-Item -Recurse -Force C:\\Temp").is_err());
        assert!(validate_powershell_command("Restart-Computer").is_err());
        assert!(validate_powershell_command("").is_err());
        assert!(validate_powershell_command(&"x".repeat(1001)).is_err());
        // Shell metachars outside the allow-list.
        assert!(validate_powershell_command("Get-Date | Out-String").is_err());
    }

    #[test]
    fn service_and_guid_rules_match_python() {
        assert!(validate_service_name("Spooler").is_ok());
        assert!(validate_service_name("winlogon").is_err());
        assert!(validate_service_name("Winlogon").is_err());
        assert!(validate_service_name("bad;name").is_err());
        assert!(validate_power_plan_guid("381b4222-f694-41f0-9a31-0123456789ab").is_ok());
        assert!(validate_power_plan_guid("{381B4222-F694-41F0-9A31-0123456789AB}").is_ok());
        assert!(validate_power_plan_guid("not-a-guid").is_err());
    }
}
