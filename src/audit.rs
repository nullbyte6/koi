//! Append-only record of every tool call, stored in SQLite.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, Row, params};

use crate::vault_lookup;

/// One recorded call, with its time in local time.
pub struct Call {
    pub time: String,
    pub tool: String,
    pub arguments: String,
    pub decision: String,
    pub result: String,
}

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

    /// Returns the calls of the last `days` days, today included, newest first. Those that
    /// looked into the password vault are left out.
    pub fn recent(&self, days: u32) -> rusqlite::Result<Vec<Call>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT strftime('%Y-%m-%d %H:%M', created_at, 'localtime'),
                    tool, arguments, decision, result
             FROM tool_calls
             WHERE date(created_at, 'localtime') > date('now', 'localtime', ?1) AND tool != ?2
             ORDER BY id DESC",
        )?;
        statement
            .query_map(
                params![format!("-{days} days"), vault_lookup::TOOL],
                |row: &Row<'_>| {
                    Ok(Call {
                        time: row.get(0)?,
                        tool: row.get(1)?,
                        arguments: row.get(2)?,
                        decision: row.get(3)?,
                        result: row.get(4)?,
                    })
                },
            )?
            .collect()
    }

    /// Returns each of the last `days` days, oldest first, as `YYYY-MM-DD`.
    pub fn days(&self, days: u32) -> rusqlite::Result<Vec<String>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "WITH RECURSIVE back(offset) AS (
                 SELECT ?1 - 1 UNION ALL SELECT offset - 1 FROM back WHERE offset > 0
             )
             SELECT date('now', 'localtime', '-' || offset || ' days') FROM back",
        )?;
        statement
            .query_map(params![days], |row: &Row<'_>| row.get(0))?
            .collect()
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
