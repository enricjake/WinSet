//! Windows platform layer for the Rust rewrite (Phase 2): typed
//! registry backend behind `winset_core::platform::RegistryBackend`,
//! the allow-listed PowerShell runner, system restore points,
//! elevation, and the OS light-theme probe.
//!
//! On non-Windows hosts the Windows-only operations are stubs
//! returning `Unsupported`/`false`/`None`, so the workspace builds
//! and tests anywhere; real implementations are `#[cfg(windows)]`,
//! type-checked against `x86_64-pc-windows-gnu` locally and exercised
//! for real by CI on `windows-latest`.

pub mod powershell;
pub mod registry;
pub mod system;

use thiserror::Error;

pub use winset_core::settings::Hive;
pub use winset_core::settings::RegistryValue;

impl From<PlatformError> for winset_core::CoreError {
    fn from(error: PlatformError) -> Self {
        match error {
            PlatformError::Unsupported(msg) => winset_core::CoreError::Platform(msg),
            PlatformError::Win32 { code, message } => {
                winset_core::CoreError::Platform(format!("Windows error {code:#x}: {message}"))
            }
            PlatformError::InvalidHive(name) => {
                winset_core::CoreError::Validation(format!("invalid registry hive: {name}"))
            }
        }
    }
}

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("unsupported on this platform: {0}")]
    Unsupported(String),
    #[error("Windows API error {code:#x}: {message}")]
    Win32 { code: i32, message: String },
    #[error("invalid registry hive: {0}")]
    InvalidHive(String),
}

#[cfg(windows)]
fn win32_error(e: windows::core::Error) -> PlatformError {
    PlatformError::Win32 {
        code: e.code().0,
        message: e.to_string(),
    }
}

/// Sentinel appended to the relaunch command line so the elevated
/// copy knows a relaunch already happened (loop guard, as in Python).
pub const ELEVATED_SENTINEL: &str = "--winset-elevated";

/// True when the current process token is elevated.
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        is_elevated_windows().unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
fn is_elevated_windows() -> Result<bool, PlatformError> {
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ACCESS_MASK, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    // SAFETY: GetCurrentProcess returns a pseudo-handle that must not
    // be closed; OpenProcessToken duplicates it into an owned token
    // handle that we close on every path below.
    unsafe {
        let process = GetCurrentProcess();
        let mut token = windows::Win32::Foundation::HANDLE::default();
        OpenProcessToken(process, TOKEN_ACCESS_MASK(TOKEN_QUERY.0), &mut token)
            .map_err(win32_error)?;

        let mut size: u32 = 0;
        // First call with a null buffer reports the required size.
        let _ = GetTokenInformation(token, TokenElevation, None, 0, &mut size);
        let mut buffer = vec![0u8; size as usize];
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        );
        let _ = windows::Win32::Foundation::CloseHandle(token);
        result.map_err(win32_error)?;
        let elevation = buffer.as_ptr().cast::<TOKEN_ELEVATION>();
        Ok((*elevation).TokenIsElevated != 0)
    }
}

/// Relaunch the current executable elevated (`runas`), appending
/// [`ELEVATED_SENTINEL`] to the arguments. Returns the raw
/// ShellExecuteW result (> 32 = success, <= 32 = error code).
pub fn relaunch_as_admin() -> Result<i32, PlatformError> {
    #[cfg(windows)]
    {
        relaunch_windows()
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::Unsupported(
            "elevated relaunch requires Windows".into(),
        ))
    }
}

#[cfg(windows)]
fn relaunch_windows() -> Result<i32, PlatformError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

    let exe = std::env::current_exe().map_err(|e| PlatformError::Win32 {
        code: -1,
        message: e.to_string(),
    })?;
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    args.push(std::ffi::OsString::from(ELEVATED_SENTINEL));
    let params = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");

    let exe_wide: Vec<u16> = exe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let params_wide: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain(std::iter::once(0)).collect();

    // SAFETY: all strings are NUL-terminated UTF-16 buffers that stay
    // alive for the duration of the call; null hwnd/cwd are allowed.
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::PCWSTR(verb.as_ptr()),
            windows::core::PCWSTR(exe_wide.as_ptr()),
            windows::core::PCWSTR(params_wide.as_ptr()),
            windows::core::PCWSTR::null(),
            SW_SHOW,
        )
    };
    Ok(result.0 as i32)
}

/// Read a REG_DWORD value. `Ok(None)` = value/key not present.
pub fn read_dword(hive: Hive, subkey: &str, value: &str) -> Result<Option<u32>, PlatformError> {
    #[cfg(windows)]
    {
        read_dword_windows(hive, subkey, value)
    }
    #[cfg(not(windows))]
    {
        let _ = (hive, subkey, value);
        Err(PlatformError::Unsupported(
            "registry access requires Windows".into(),
        ))
    }
}

/// Write a REG_DWORD value, creating the key if needed.
pub fn write_dword(hive: Hive, subkey: &str, value: &str, data: u32) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        write_dword_windows(hive, subkey, value, data)
    }
    #[cfg(not(windows))]
    {
        let _ = (hive, subkey, value, data);
        Err(PlatformError::Unsupported(
            "registry access requires Windows".into(),
        ))
    }
}

/// Delete a value. `Ok(false)` = value/key was not present.
pub fn delete_value(hive: Hive, subkey: &str, value: &str) -> Result<bool, PlatformError> {
    #[cfg(windows)]
    {
        delete_value_windows(hive, subkey, value)
    }
    #[cfg(not(windows))]
    {
        let _ = (hive, subkey, value);
        Err(PlatformError::Unsupported(
            "registry access requires Windows".into(),
        ))
    }
}

/// The Windows "apps use light theme" setting, if readable:
/// `Some(true)` = light apps, `Some(false)` = dark apps.
pub fn apps_use_light_theme() -> Option<bool> {
    read_dword(
        Hive::CurrentUser,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .ok()
    .flatten()
    .map(|v| v == 1)
}

#[cfg(windows)]
pub(crate) mod win {
    use super::{Hive, PlatformError};
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, KEY_READ, KEY_SET_VALUE, REG_CREATE_KEY_DISPOSITION, REG_DWORD,
        REG_OPTION_NON_VOLATILE, REG_VALUE_TYPE,
    };

    /// windows 0.62 registry APIs return WIN32_ERROR, not Result.
    pub fn check(result: WIN32_ERROR) -> Result<(), PlatformError> {
        if result.0 == 0 {
            Ok(())
        } else {
            Err(PlatformError::Win32 {
                code: result.0 as i32,
                message: format!("WIN32_ERROR {}", result.0),
            })
        }
    }

    pub struct RegKey(pub HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            // SAFETY: handle came from a successful open/create call
            // and is closed exactly once here.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    pub fn hkey(hive: Hive) -> HKEY {
        match hive {
            Hive::CurrentUser => windows::Win32::System::Registry::HKEY_CURRENT_USER,
            Hive::LocalMachine => windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            Hive::ClassesRoot => windows::Win32::System::Registry::HKEY_CLASSES_ROOT,
            Hive::CurrentConfig => windows::Win32::System::Registry::HKEY_CURRENT_CONFIG,
            Hive::Users => windows::Win32::System::Registry::HKEY_USERS,
        }
    }

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn open(hive: Hive, subkey: &str, write: bool) -> Result<RegKey, PlatformError> {
        let wide = wide(subkey);
        let access = if write {
            KEY_READ | KEY_SET_VALUE
        } else {
            KEY_READ
        };
        let mut handle = HKEY::default();
        // SAFETY: `wide` is NUL-terminated UTF-16 alive for the call;
        // on success `handle` is owned by the returned RegKey.
        let result = unsafe {
            RegOpenKeyExW(
                hkey(hive),
                windows::core::PCWSTR(wide.as_ptr()),
                None,
                access,
                &mut handle,
            )
        };
        check(result)?;
        Ok(RegKey(handle))
    }

    pub fn open_or_create(hive: Hive, subkey: &str) -> Result<RegKey, PlatformError> {
        let wide = wide(subkey);
        let mut handle = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: as above; disposition is only observed by us.
        let result = unsafe {
            RegCreateKeyExW(
                hkey(hive),
                windows::core::PCWSTR(wide.as_ptr()),
                None,
                windows::core::PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_SET_VALUE,
                None,
                &mut handle,
                Some(&mut disposition),
            )
        };
        check(result)?;
        Ok(RegKey(handle))
    }

    /// # Safety
    /// `key` must be a valid open registry key; `value_wide` a
    /// NUL-terminated UTF-16 string owned by the caller for the call.
    pub unsafe fn query_dword(key: HKEY, value_wide: &[u16]) -> Result<Option<u32>, PlatformError> {
        let mut buffer = [0u8; 4];
        let mut size = buffer.len() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        let result = RegQueryValueExW(
            key,
            windows::core::PCWSTR(value_wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut size),
        );
        if result.0 == 0 {
            Ok(Some(u32::from_le_bytes(buffer)))
        } else if result.0 == 2 {
            // ERROR_FILE_NOT_FOUND (key or value absent)
            Ok(None)
        } else {
            Err(check(result).unwrap_err())
        }
    }

    /// # Safety
    /// Same requirements as `query_dword`.
    pub unsafe fn set_dword(key: HKEY, value_wide: &[u16], data: u32) -> Result<(), PlatformError> {
        let bytes = data.to_le_bytes();
        check(RegSetValueExW(
            key,
            windows::core::PCWSTR(value_wide.as_ptr()),
            None,
            REG_DWORD,
            Some(&bytes),
        ))
    }

    /// # Safety
    /// Same requirements as `query_dword`.
    pub unsafe fn delete(key: HKEY, value_wide: &[u16]) -> Result<bool, PlatformError> {
        let result = RegDeleteValueW(key, windows::core::PCWSTR(value_wide.as_ptr()));
        match result.0 {
            0 => Ok(true),
            2 => Ok(false), // ERROR_FILE_NOT_FOUND
            _ => Err(check(result).unwrap_err()),
        }
    }
}

#[cfg(windows)]
fn read_dword_windows(hive: Hive, subkey: &str, value: &str) -> Result<Option<u32>, PlatformError> {
    use win::{open, wide};
    let key = match open(hive, subkey, false) {
        Ok(k) => k,
        Err(PlatformError::Win32 { code, .. }) if code == 2 => return Ok(None),
        Err(e) => return Err(e),
    };
    // SAFETY: key handle is owned by `key` for the whole call.
    unsafe { win::query_dword(key.0, &wide(value)) }
}

#[cfg(windows)]
fn write_dword_windows(
    hive: Hive,
    subkey: &str,
    value: &str,
    data: u32,
) -> Result<(), PlatformError> {
    let key = win::open_or_create(hive, subkey)?;
    // SAFETY: key handle is owned by `key` for the whole call.
    unsafe { win::set_dword(key.0, &win::wide(value), data) }
}

#[cfg(windows)]
fn delete_value_windows(hive: Hive, subkey: &str, value: &str) -> Result<bool, PlatformError> {
    let key = match win::open(hive, subkey, true) {
        Ok(k) => k,
        Err(PlatformError::Win32 { code, .. }) if code == 2 => return Ok(false),
        Err(e) => return Err(e),
    };
    // SAFETY: key handle is owned by `key` for the whole call.
    unsafe { win::delete(key.0, &win::wide(value)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hive_from_registry_name() {
        assert_eq!(
            Hive::from_registry_name("HKEY_CURRENT_USER").unwrap(),
            Hive::CurrentUser
        );
        assert_eq!(
            Hive::from_registry_name("HKLM").unwrap(),
            Hive::LocalMachine
        );
        assert!(Hive::from_registry_name("HKEY_NOPE").is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn stubs_are_unsupported_off_windows() {
        assert!(!is_elevated());
        assert!(matches!(
            relaunch_as_admin(),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(read_dword(Hive::CurrentUser, "Software\\X", "Y").is_err());
        assert_eq!(apps_use_light_theme(), None);
    }

    #[cfg(windows)]
    #[test]
    fn registry_dword_round_trip() {
        let subkey = r"Software\WinSet\RustSpikeTest";
        write_dword(Hive::CurrentUser, subkey, "Probe", 42).unwrap();
        assert_eq!(
            read_dword(Hive::CurrentUser, subkey, "Probe").unwrap(),
            Some(42)
        );
        assert!(delete_value(Hive::CurrentUser, subkey, "Probe").unwrap());
        assert_eq!(
            read_dword(Hive::CurrentUser, subkey, "Probe").unwrap(),
            None
        );
    }
}
