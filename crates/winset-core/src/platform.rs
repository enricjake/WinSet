//! Platform abstraction (Phase 2): the registry operations WinSet
//! needs, behind a trait so core logic is testable with an in-memory
//! fake and the real implementation lives in `winset-windows`.
//! Mirrors Python `RegistryHandler`'s public surface
//! (read/write/delete values, key existence, bulk operations).
//! All implementations must apply the same validation as the Python
//! handler (`validate_registry_key_path` / `validate_value_name`).

use crate::settings::{Hive, RegistryValue};
use crate::CoreResult;
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

pub trait RegistryBackend: Send + Sync {
    fn read_value(
        &self,
        hive: Hive,
        key_path: &str,
        value_name: &str,
    ) -> CoreResult<Option<RegistryValue>>;

    fn write_value(
        &self,
        hive: Hive,
        key_path: &str,
        value_name: &str,
        value: &RegistryValue,
    ) -> CoreResult<()>;

    /// Returns `false` when the value (or key) was not present.
    fn delete_value(&self, hive: Hive, key_path: &str, value_name: &str) -> CoreResult<bool>;

    fn key_exists(&self, hive: Hive, key_path: &str) -> CoreResult<bool>;

    /// Bulk read (Python `read_multiple_values`): missing values
    /// simply do not appear in the result map.
    fn read_multiple_values(
        &self,
        targets: &[(Hive, &str, &str)],
    ) -> CoreResult<BTreeMap<(Hive, String, String), RegistryValue>> {
        let mut out = BTreeMap::new();
        for (hive, key_path, value_name) in targets {
            if let Some(value) = self.read_value(*hive, key_path, value_name)? {
                out.insert((*hive, key_path.to_string(), value_name.to_string()), value);
            }
        }
        Ok(out)
    }

    /// Bulk write (Python `write_multiple_values`): truth is keyed by
    /// `(hive, key_path, value_name)` like the Python dict keys.
    fn write_multiple_values(
        &self,
        operations: &[(Hive, &str, &str, RegistryValue)],
    ) -> CoreResult<BTreeMap<(Hive, String, String), bool>> {
        let mut out = BTreeMap::new();
        for (hive, key_path, value_name, value) in operations {
            let ok = self.write_value(*hive, key_path, value_name, value).is_ok();
            out.insert((*hive, key_path.to_string(), value_name.to_string()), ok);
        }
        Ok(out)
    }
}

fn validate(hive: Hive, key_path: &str, value_name: &str) -> CoreResult<()> {
    let _ = hive;
    crate::validate::validate_registry_key_path(key_path)?;
    crate::validate::validate_value_name(value_name)
}

/// In-memory `RegistryBackend` for tests and development.
/// Writes create keys implicitly, like the real registry.
#[derive(Debug, Default)]
pub struct MemoryRegistry {
    values: Mutex<BTreeMap<(Hive, String, String), RegistryValue>>,
    keys: Mutex<HashSet<(Hive, String)>>,
}

impl MemoryRegistry {
    pub fn new() -> Self {
        Self::default()
    }
}

impl RegistryBackend for MemoryRegistry {
    fn read_value(
        &self,
        hive: Hive,
        key_path: &str,
        value_name: &str,
    ) -> CoreResult<Option<RegistryValue>> {
        validate(hive, key_path, value_name)?;
        let map = self.values.lock().expect("memory registry poisoned");
        Ok(map
            .get(&(hive, key_path.to_string(), value_name.to_string()))
            .cloned())
    }

    fn write_value(
        &self,
        hive: Hive,
        key_path: &str,
        value_name: &str,
        value: &RegistryValue,
    ) -> CoreResult<()> {
        validate(hive, key_path, value_name)?;
        self.keys
            .lock()
            .expect("memory registry poisoned")
            .insert((hive, key_path.to_string()));
        self.values
            .lock()
            .expect("memory registry poisoned")
            .insert(
                (hive, key_path.to_string(), value_name.to_string()),
                value.clone(),
            );
        Ok(())
    }

    fn delete_value(&self, hive: Hive, key_path: &str, value_name: &str) -> CoreResult<bool> {
        validate(hive, key_path, value_name)?;
        let mut map = self.values.lock().expect("memory registry poisoned");
        Ok(map
            .remove(&(hive, key_path.to_string(), value_name.to_string()))
            .is_some())
    }

    fn key_exists(&self, hive: Hive, key_path: &str) -> CoreResult<bool> {
        crate::validate::validate_registry_key_path(key_path)?;
        Ok(self
            .keys
            .lock()
            .expect("memory registry poisoned")
            .contains(&(hive, key_path.to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Hive;

    #[test]
    fn memory_registry_crud_and_bulk() {
        let reg = MemoryRegistry::new();
        let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

        assert_eq!(
            reg.read_value(Hive::CurrentUser, key, "Hidden").unwrap(),
            None
        );
        assert!(!reg.key_exists(Hive::CurrentUser, key).unwrap());

        reg.write_value(Hive::CurrentUser, key, "Hidden", &RegistryValue::DWord(1))
            .unwrap();
        reg.write_value(
            Hive::CurrentUser,
            key,
            "HideFileExt",
            &RegistryValue::DWord(0),
        )
        .unwrap();
        assert!(reg.key_exists(Hive::CurrentUser, key).unwrap());
        assert_eq!(
            reg.read_value(Hive::CurrentUser, key, "Hidden").unwrap(),
            Some(RegistryValue::DWord(1))
        );

        let many = reg
            .read_multiple_values(&[
                (Hive::CurrentUser, key, "Hidden"),
                (Hive::CurrentUser, key, "Missing"),
            ])
            .unwrap();
        assert_eq!(many.len(), 1);

        let written = reg
            .write_multiple_values(&[(
                Hive::LocalMachine,
                r"Software\WinSet\Test",
                "Flag",
                RegistryValue::Sz("yes".into()),
            )])
            .unwrap();
        assert!(written.values().all(|v| *v));

        assert!(reg.delete_value(Hive::CurrentUser, key, "Hidden").unwrap());
        assert!(!reg.delete_value(Hive::CurrentUser, key, "Hidden").unwrap());
    }

    #[test]
    fn memory_registry_enforces_validation() {
        let reg = MemoryRegistry::new();
        // Blocked path (SAM segment) must be rejected on write/read.
        // (Python's pattern is `\\SAM\\`, so it needs a trailing segment.)
        assert!(reg
            .write_value(
                Hive::LocalMachine,
                r"System\CurrentControlSet\SAM\Servers",
                "X",
                &RegistryValue::DWord(1)
            )
            .is_err());
        assert!(reg
            .read_value(Hive::CurrentUser, r"Software\Bad;Path", "X")
            .is_err());
        assert!(reg
            .write_value(
                Hive::CurrentUser,
                "Software\\Ok",
                ".dot",
                &RegistryValue::DWord(1)
            )
            .is_err());
    }
}
