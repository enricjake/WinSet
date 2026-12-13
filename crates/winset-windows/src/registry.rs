//! Typed registry backend (`RegistryBackend`) over the `windows`
//! crate, porting Python `RegistryHandler`'s read/write/delete/
//! exists semantics for all six registry value types.
//!
//! Validation (key path + value name) runs through `winset-core`
//! before any API call, identical to the Python handler.

use crate::{Hive, PlatformError};
use winset_core::platform::RegistryBackend;
use winset_core::settings::RegistryValue;
use winset_core::{CoreError, CoreResult};

/// The real Windows registry backend.
#[derive(Debug, Default, Clone)]
pub struct WindowsRegistry;

#[cfg(windows)]
use crate::win::check;

#[cfg_attr(not(windows), allow(dead_code))]
fn platform<T>(result: Result<T, PlatformError>) -> CoreResult<T> {
    result.map_err(CoreError::from)
}

fn validate(hive: Hive, key_path: &str, value_name: &str) -> CoreResult<()> {
    let _ = hive;
    winset_core::validate::validate_registry_key_path(key_path)?;
    winset_core::validate::validate_value_name(value_name)
}

#[cfg(windows)]
fn err_code(error: &PlatformError) -> Option<i32> {
    match error {
        PlatformError::Win32 { code, .. } => Some(*code),
        _ => None,
    }
}

#[cfg(windows)]
fn is_not_found(error: &PlatformError) -> bool {
    err_code(error) == Some(2) // ERROR_FILE_NOT_FOUND
}

#[cfg(windows)]
mod win {
    use windows::Win32::System::Registry::REG_VALUE_TYPE;

    pub const TYPE_SZ: REG_VALUE_TYPE = windows::Win32::System::Registry::REG_SZ;
    pub const TYPE_EXPAND_SZ: REG_VALUE_TYPE = windows::Win32::System::Registry::REG_EXPAND_SZ;
    pub const TYPE_DWORD: REG_VALUE_TYPE = windows::Win32::System::Registry::REG_DWORD;
    pub const TYPE_QWORD: REG_VALUE_TYPE = windows::Win32::System::Registry::REG_QWORD;
    pub const TYPE_BINARY: REG_VALUE_TYPE = windows::Win32::System::Registry::REG_BINARY;
    pub const TYPE_MULTI_SZ: REG_VALUE_TYPE = windows::Win32::System::Registry::REG_MULTI_SZ;

    pub fn error_is_not_found(result: windows::Win32::Foundation::WIN32_ERROR) -> bool {
        result.0 == 2
    }

    pub fn error_is_more_data(result: windows::Win32::Foundation::WIN32_ERROR) -> bool {
        result.0 == 234 // ERROR_MORE_DATA
    }
}

#[cfg(windows)]
fn decode_string_value(bytes: &[u8]) -> CoreResult<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let units = trim_trailing_nuls(&units);
    String::from_utf16(units).map_err(|e| CoreError::Parse(format!("invalid UTF-16 string: {e}")))
}

#[cfg(windows)]
fn trim_trailing_nuls(units: &[u16]) -> &[u16] {
    let mut end = units.len();
    while end > 0 && units[end - 1] == 0 {
        end -= 1;
    }
    &units[..end]
}

#[cfg(windows)]
fn decode(kind: u32, data: &[u8]) -> CoreResult<RegistryValue> {
    use crate::registry::win::{
        TYPE_BINARY, TYPE_DWORD, TYPE_EXPAND_SZ, TYPE_MULTI_SZ, TYPE_QWORD, TYPE_SZ,
    };
    if kind == TYPE_SZ.0 {
        Ok(RegistryValue::Sz(decode_string_value(data)?))
    } else if kind == TYPE_EXPAND_SZ.0 {
        Ok(RegistryValue::ExpandSz(decode_string_value(data)?))
    } else if kind == TYPE_DWORD.0 {
        if data.len() < 4 {
            return Err(CoreError::Parse(format!(
                "REG_DWORD too short: {} bytes",
                data.len()
            )));
        }
        Ok(RegistryValue::DWord(u32::from_le_bytes(
            data[..4].try_into().unwrap(),
        )))
    } else if kind == TYPE_QWORD.0 {
        if data.len() < 8 {
            return Err(CoreError::Parse(format!(
                "REG_QWORD too short: {} bytes",
                data.len()
            )));
        }
        Ok(RegistryValue::QWord(u64::from_le_bytes(
            data[..8].try_into().unwrap(),
        )))
    } else if kind == TYPE_MULTI_SZ.0 {
        let units: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        let mut items = Vec::new();
        for part in units.split(|u| *u == 0) {
            if part.is_empty() {
                continue;
            }
            items.push(
                String::from_utf16(part)
                    .map_err(|e| CoreError::Parse(format!("invalid UTF-16 multi-sz: {e}")))?,
            );
        }
        Ok(RegistryValue::MultiSz(items))
    } else if kind == TYPE_BINARY.0 {
        Ok(RegistryValue::Binary(data.to_vec()))
    } else {
        Err(CoreError::Platform(format!(
            "unsupported registry value type {kind}"
        )))
    }
}

#[cfg(windows)]
fn encode(value: &RegistryValue) -> (u32, Vec<u8>) {
    use crate::registry::win::{
        TYPE_BINARY, TYPE_DWORD, TYPE_EXPAND_SZ, TYPE_MULTI_SZ, TYPE_QWORD, TYPE_SZ,
    };
    fn string_bytes(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|u| u.to_le_bytes())
            .collect()
    }
    match value {
        RegistryValue::Sz(s) => (TYPE_SZ.0, string_bytes(s)),
        RegistryValue::ExpandSz(s) => (TYPE_EXPAND_SZ.0, string_bytes(s)),
        RegistryValue::DWord(n) => (TYPE_DWORD.0, n.to_le_bytes().to_vec()),
        RegistryValue::QWord(n) => (TYPE_QWORD.0, n.to_le_bytes().to_vec()),
        RegistryValue::Binary(bytes) => (TYPE_BINARY.0, bytes.clone()),
        RegistryValue::MultiSz(items) => {
            let mut units: Vec<u16> = Vec::new();
            for item in items {
                units.extend(item.encode_utf16());
                units.push(0);
            }
            units.push(0); // terminating empty string
            (
                TYPE_MULTI_SZ.0,
                units.iter().flat_map(|u| u.to_le_bytes()).collect(),
            )
        }
    }
}

#[cfg(windows)]
fn read_typed(
    hive: Hive,
    key_path: &str,
    value_name: &str,
) -> Result<Option<RegistryValue>, PlatformError> {
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_VALUE_TYPE};
    let key = match crate::win::open(hive, key_path, false) {
        Ok(k) => k,
        Err(e) if is_not_found(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    let name_wide = crate::win::wide(value_name);
    // Size query first (data = None).
    let mut kind = REG_VALUE_TYPE::default();
    let mut size: u32 = 0;
    let result = unsafe {
        RegQueryValueExW(
            key.0,
            windows::core::PCWSTR(name_wide.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if crate::registry::win::error_is_not_found(result) {
        return Ok(None);
    }
    check(result)?;
    let mut buffer = vec![0u8; size as usize];
    let mut size2 = size;
    let result2 = unsafe {
        RegQueryValueExW(
            key.0,
            windows::core::PCWSTR(name_wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut size2),
        )
    };
    if crate::registry::win::error_is_more_data(result2) {
        let mut resized = vec![0u8; size2 as usize];
        let mut size3 = resized.len() as u32;
        let result3 = unsafe {
            RegQueryValueExW(
                key.0,
                windows::core::PCWSTR(name_wide.as_ptr()),
                None,
                Some(&mut kind),
                Some(resized.as_mut_ptr()),
                Some(&mut size3),
            )
        };
        check(result3)?;
        resized.truncate(size3 as usize);
        buffer = resized;
    } else {
        check(result2)?;
        buffer.truncate(size2 as usize);
    }
    Ok(Some(decode(kind.0, &buffer).map_err(|e| match e {
        CoreError::Platform(msg) => PlatformError::Unsupported(msg),
        other => PlatformError::Unsupported(other.to_string()),
    })?))
}

#[cfg(windows)]
fn write_typed(
    hive: Hive,
    key_path: &str,
    value_name: &str,
    value: &RegistryValue,
) -> Result<(), PlatformError> {
    use windows::Win32::System::Registry::{RegSetValueExW, REG_VALUE_TYPE};
    let key = crate::win::open_or_create(hive, key_path)?;
    let (kind, bytes) = encode(value);
    // SAFETY: key handle owned by `key`; name_wide NUL-terminated.
    let result = unsafe {
        RegSetValueExW(
            key.0,
            windows::core::PCWSTR(crate::win::wide(value_name).as_ptr()),
            None,
            REG_VALUE_TYPE(kind),
            Some(&bytes),
        )
    };
    check(result)
}

#[cfg(windows)]
fn delete_typed(hive: Hive, key_path: &str, value_name: &str) -> Result<bool, PlatformError> {
    let key = match crate::win::open(hive, key_path, true) {
        Ok(k) => k,
        Err(e) if is_not_found(&e) => return Ok(false),
        Err(e) => return Err(e),
    };
    // SAFETY: key handle owned by `key` for the call.
    unsafe { crate::win::delete(key.0, &crate::win::wide(value_name)) }
}

/// Delete a whole key tree (used by tests to clean up probe keys).
#[cfg(windows)]
pub fn delete_tree(hive: Hive, subkey: &str) -> Result<(), PlatformError> {
    use windows::Win32::System::Registry::RegDeleteTreeW;
    let wide = crate::win::wide(subkey);
    // SAFETY: wide is NUL-terminated UTF-16 alive for the call.
    let result =
        unsafe { RegDeleteTreeW(crate::win::hkey(hive), windows::core::PCWSTR(wide.as_ptr())) };
    if result.0 == 2 {
        return Ok(());
    }
    check(result)
}

#[cfg(not(windows))]
pub fn delete_tree(_hive: Hive, _subkey: &str) -> Result<(), PlatformError> {
    Err(PlatformError::Unsupported(
        "registry access requires Windows".into(),
    ))
}

impl RegistryBackend for WindowsRegistry {
    fn read_value(
        &self,
        hive: Hive,
        key_path: &str,
        value_name: &str,
    ) -> CoreResult<Option<RegistryValue>> {
        validate(hive, key_path, value_name)?;
        #[cfg(windows)]
        {
            platform(read_typed(hive, key_path, value_name))
        }
        #[cfg(not(windows))]
        {
            let _ = (hive, key_path, value_name);
            Err(CoreError::Platform(
                "registry access requires Windows".into(),
            ))
        }
    }

    fn write_value(
        &self,
        hive: Hive,
        key_path: &str,
        value_name: &str,
        value: &RegistryValue,
    ) -> CoreResult<()> {
        validate(hive, key_path, value_name)?;
        #[cfg(windows)]
        {
            platform(write_typed(hive, key_path, value_name, value))
        }
        #[cfg(not(windows))]
        {
            let _ = (hive, key_path, value_name, value);
            Err(CoreError::Platform(
                "registry access requires Windows".into(),
            ))
        }
    }

    fn delete_value(&self, hive: Hive, key_path: &str, value_name: &str) -> CoreResult<bool> {
        validate(hive, key_path, value_name)?;
        #[cfg(windows)]
        {
            platform(delete_typed(hive, key_path, value_name))
        }
        #[cfg(not(windows))]
        {
            let _ = (hive, key_path, value_name);
            Err(CoreError::Platform(
                "registry access requires Windows".into(),
            ))
        }
    }

    fn key_exists(&self, hive: Hive, key_path: &str) -> CoreResult<bool> {
        winset_core::validate::validate_registry_key_path(key_path)?;
        #[cfg(windows)]
        {
            match crate::win::open(hive, key_path, false) {
                Ok(_) => Ok(true),
                Err(e) if is_not_found(&e) => Ok(false),
                Err(e) => Err(CoreError::from(e)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (hive, key_path);
            Err(CoreError::Platform(
                "registry access requires Windows".into(),
            ))
        }
    }
}

pub const WIN32_ERROR_FILE_NOT_FOUND: i32 = 2;

#[cfg(windows)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_value_types_round_trip() {
        let backend = WindowsRegistry;
        let hive = Hive::CurrentUser;
        let key = r"Software\WinSet\RustPhase2Test";
        let cases: Vec<(&str, RegistryValue)> = vec![
            ("SzVal", RegistryValue::Sz("hello ✓".into())),
            ("DwordVal", RegistryValue::DWord(42)),
            ("QwordVal", RegistryValue::QWord(0x0123_4567_89AB_CDEF)),
            ("BinaryVal", RegistryValue::Binary(vec![1, 2, 255, 0])),
            (
                "MultiVal",
                RegistryValue::MultiSz(vec!["one".into(), "two".into()]),
            ),
            (
                "ExpandVal",
                RegistryValue::ExpandSz(r"%SystemRoot%\Temp".into()),
            ),
        ];
        for (name, value) in &cases {
            backend.write_value(hive, key, name, value).unwrap();
            assert_eq!(
                backend.read_value(hive, key, name).unwrap().as_ref(),
                Some(value),
                "round-trip failed for {name}"
            );
        }
        assert!(backend.key_exists(hive, key).unwrap());
        for (name, _) in &cases {
            assert!(backend.delete_value(hive, key, name).unwrap());
            assert_eq!(backend.read_value(hive, key, name).unwrap(), None);
        }
        let _ = delete_tree(hive, key);
    }

    #[test]
    fn backend_enforces_validation() {
        let backend = WindowsRegistry;
        // Blocked path must be rejected before any API call.
        assert!(backend
            .write_value(
                Hive::LocalMachine,
                r"System\CurrentControlSet\SAM\Servers",
                "X",
                &RegistryValue::DWord(1)
            )
            .is_err());
    }
}
