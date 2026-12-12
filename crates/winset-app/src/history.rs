//! Change-history store: same SQLite schema and on-disk location as
//! the Python app (`%LOCALAPPDATA%\WinSet\history.db`, `changes`
//! table), so history carries over the cutover untouched.

use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use winset_core::settings::Hive;

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    pub id: i64,
    pub timestamp: String,
    pub setting_id: String,
    pub setting_name: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub value_type: String,
    pub hive: String,
    pub key_path: String,
    pub value_name: String,
    pub success: bool,
    pub reverted: bool,
}

pub fn default_history_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()));
    base.join("WinSet").join("history.db")
}

pub struct HistoryStore {
    conn: Connection,
}

impl HistoryStore {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS changes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp TEXT NOT NULL,
                setting_id TEXT NOT NULL,
                setting_name TEXT NOT NULL,
                old_value TEXT,
                new_value TEXT,
                value_type TEXT NOT NULL,
                hive TEXT NOT NULL,
                key_path TEXT NOT NULL,
                value_name TEXT NOT NULL,
                success INTEGER DEFAULT 1,
                reverted INTEGER DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_timestamp ON changes(timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_setting_id ON changes(setting_id);
            CREATE INDEX IF NOT EXISTS idx_success ON changes(success);",
        )?;
        Ok(Self { conn })
    }

    pub fn open_default() -> rusqlite::Result<Self> {
        Self::open(&default_history_path())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn log_change(
        &self,
        setting_id: &str,
        setting_name: &str,
        hive: Hive,
        key_path: &str,
        value_name: &str,
        value_type: &str,
        old_value: Option<&str>,
        new_value: Option<&str>,
        success: bool,
    ) -> rusqlite::Result<i64> {
        let timestamp = chrono_now();
        self.conn.execute(
            "INSERT INTO changes
             (timestamp, setting_id, setting_name, old_value, new_value,
              value_type, hive, key_path, value_name, success, reverted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
            params![
                timestamp,
                setting_id,
                setting_name,
                old_value,
                new_value,
                value_type,
                hive.registry_name(),
                key_path,
                value_name,
                success as i32,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn history(&self, limit: i64) -> rusqlite::Result<Vec<HistoryRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, timestamp, setting_id, setting_name, old_value, new_value,
                    value_type, hive, key_path, value_name, success, reverted
             FROM changes ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |row| {
            Ok(HistoryRow {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                setting_id: row.get(2)?,
                setting_name: row.get(3)?,
                old_value: row.get(4)?,
                new_value: row.get(5)?,
                value_type: row.get(6)?,
                hive: row.get(7)?,
                key_path: row.get(8)?,
                value_name: row.get(9)?,
                success: row.get::<_, i32>(10)? != 0,
                reverted: row.get::<_, i32>(11)? != 0,
            })
        })?;
        rows.collect()
    }

    pub fn get(&self, id: i64) -> rusqlite::Result<Option<HistoryRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, timestamp, setting_id, setting_name, old_value, new_value,
                    value_type, hive, key_path, value_name, success, reverted
             FROM changes WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(HistoryRow {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                setting_id: row.get(2)?,
                setting_name: row.get(3)?,
                old_value: row.get(4)?,
                new_value: row.get(5)?,
                value_type: row.get(6)?,
                hive: row.get(7)?,
                key_path: row.get(8)?,
                value_name: row.get(9)?,
                success: row.get::<_, i32>(10)? != 0,
                reverted: row.get::<_, i32>(11)? != 0,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn mark_reverted(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("UPDATE changes SET reverted = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }
}

/// Current local time as `YYYY-MM-DDTHH:MM:SS` (Python used
/// `datetime.now().isoformat()`; seconds precision is enough here and
/// avoids a chrono dependency).
pub(crate) fn chrono_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Civil date from days since epoch (Howard Hinnant's algorithm),
    // UTC — timestamps are display-only, exact tz is not contractual.
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let (hour, min, sec) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_and_read_back() {
        let dir = std::env::temp_dir().join(format!("winset-history-test-{}", std::process::id()));
        let path = dir.join("history.db");
        let _ = std::fs::remove_file(&path);
        let store = HistoryStore::open(&path).unwrap();
        let id = store
            .log_change(
                "hidden_files",
                "Hidden Files",
                Hive::CurrentUser,
                r"Software\Test",
                "Hidden",
                "REG_DWORD",
                Some("2"),
                Some("1"),
                true,
            )
            .unwrap();
        let rows = store.history(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, id);
        assert_eq!(rows[0].new_value.as_deref(), Some("1"));
        store.mark_reverted(id).unwrap();
        assert!(store.get(id).unwrap().unwrap().reverted);
        let _ = std::fs::remove_file(&path);
    }
}
