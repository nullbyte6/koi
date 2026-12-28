//! Append-only record of every tool call, stored in SQLite.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, params};

/// Handle to the audit database.
pub struct AuditLog {
    connection: Mutex<Connection>,
}

impl AuditLog {
    /// Opens the database at `path`, creating the table on first use.
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let connection: Connection = Connection::open(path)?;
        connection.execute(
            "CREATE TABLE IF NOT EXISTS tool_calls (
                id INTEGER PRIMARY KEY,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                tool TEXT NOT NULL,
                arguments TEXT NOT NULL,
                decision TEXT NOT NULL,
                result TEXT NOT NULL
            )",
            (),
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Stores one entry and returns its identifier.
    pub fn record(&self, tool: &str, arguments: &str, decision: &str) -> rusqlite::Result<i64> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO tool_calls (tool, arguments, decision, result) VALUES (?1, ?2, ?3, '')",
            params![tool, arguments, decision],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Completes an entry with the outcome of the call.
    pub fn finish(&self, entry: i64, result: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE tool_calls SET result = ?1 WHERE id = ?2",
            params![result, entry],
        )?;
        Ok(())
    }

    /// Erases every entry.
    pub fn erase(&self) -> rusqlite::Result<()> {
        self.lock().execute_batch(
            "PRAGMA secure_delete = ON;
            DELETE FROM tool_calls;
            VACUUM;",
        )
    }

    /// Locks the connection, which stays usable even if another holder panicked.
    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(
            |poisoned: PoisonError<MutexGuard<'_, Connection>>| poisoned.into_inner(),
        )
    }
}
