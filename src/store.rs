//! Persistent memories, reminders and the journal of reversible changes, stored in SQLite.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::routine::Routine;

/// Most memories returned by a search or loaded at startup.
const MAX_MEMORIES: i64 = 40;

/// Day names indexed by the SQLite weekday number, where zero is Sunday.
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// One remembered fact.
pub struct Memory {
    pub id: i64,
    pub content: String,
    pub pinned: bool,
}

/// One reminder and the local time at which it is due.
pub struct Reminder {
    pub id: i64,
    pub content: String,
    pub due_at: String,
}

/// Lifecycle of a reminder.
#[derive(Clone, Copy)]
pub enum ReminderState {
    Pending,
    Delivered,
    Cancelled,
}

impl ReminderState {
    /// Value stored in the database.
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivered => "delivered",
            Self::Cancelled => "cancelled",
        }
    }
}

/// A saved chat as the history lists it. `age` counts the days since `date`.
pub struct ChatSummary {
    pub id: i64,
    pub title: String,
    pub date: String,
    pub age: i64,
}

/// Handle to the assistant database.
pub struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    /// Opens the database at `path`, creating its tables on first use.
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let connection: Connection = Connection::open(path)?;
        connection.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS memories USING fts5(
                content, pinned UNINDEXED, tokenize = 'unicode61 remove_diacritics 2'
            );
            CREATE TABLE IF NOT EXISTS reminders (
                id INTEGER PRIMARY KEY,
                content TEXT NOT NULL,
                due_at TEXT NOT NULL,
                state TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS routines (
                id INTEGER PRIMARY KEY,
                prompt TEXT NOT NULL,
                time TEXT NOT NULL,
                days INTEGER NOT NULL,
                next_run TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1
            );
            CREATE TABLE IF NOT EXISTS changes (
                id INTEGER PRIMARY KEY,
                change TEXT NOT NULL,
                undone INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS chats (
                id INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                content TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );",
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Current local date and time, with the day of the week.
    pub fn now_description(&self) -> rusqlite::Result<String> {
        let (weekday, time): (i64, String) = self.lock().query_row(
            "SELECT CAST(strftime('%w', 'now', 'localtime') AS INTEGER),
                    strftime('%Y-%m-%d %H:%M', 'now', 'localtime')",
            (),
            |row: &Row<'_>| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(format!(
            "{} {time}",
            WEEKDAYS[weekday.rem_euclid(7) as usize]
        ))
    }

    /// Local time `minutes` from now.
    pub fn time_after(&self, minutes: i64) -> rusqlite::Result<String> {
        self.lock().query_row(
            "SELECT strftime('%Y-%m-%d %H:%M', 'now', 'localtime', ?1)",
            params![format!("+{minutes} minutes")],
            |row: &Row<'_>| row.get(0),
        )
    }

    /// Normalizes a date and time written as `YYYY-MM-DD HH:MM`, if it is valid and in the future.
    pub fn future_time(&self, text: &str) -> rusqlite::Result<Option<String>> {
        if text.trim().len() < "YYYY-MM-DD HH:MM".len() {
            return Ok(None);
        }
        self.lock()
            .query_row(
                "SELECT strftime('%Y-%m-%d %H:%M', ?1)
                 WHERE strftime('%Y-%m-%d %H:%M', ?1) > strftime('%Y-%m-%d %H:%M', 'now', 'localtime')",
                params![text.trim()],
                |row: &Row<'_>| row.get(0),
            )
            .optional()
    }

    /// Stores a fact and returns its identifier.
    pub fn add_memory(&self, content: &str, pinned: bool) -> rusqlite::Result<i64> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO memories (content, pinned) VALUES (?1, ?2)",
            params![content, pinned],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Puts back a deleted fact under its previous identifier.
    pub fn restore_memory(&self, memory: &Memory) -> rusqlite::Result<()> {
        self.lock().execute(
            "INSERT INTO memories (rowid, content, pinned) VALUES (?1, ?2, ?3)",
            params![memory.id, memory.content, memory.pinned],
        )?;
        Ok(())
    }

    /// Returns the fact with the given identifier.
    pub fn memory(&self, id: i64) -> rusqlite::Result<Option<Memory>> {
        self.lock()
            .query_row(
                "SELECT rowid, content, pinned FROM memories WHERE rowid = ?1",
                params![id],
                read_memory,
            )
            .optional()
    }

    /// Returns every fact, newest first.
    pub fn all_memories(&self) -> rusqlite::Result<Vec<Memory>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection
            .prepare("SELECT rowid, content, pinned FROM memories ORDER BY rowid DESC")?;
        statement.query_map((), read_memory)?.collect()
    }

    /// Rewrites the fact that has the identifier of `memory`.
    pub fn update_memory(&self, memory: &Memory) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE memories SET content = ?2, pinned = ?3 WHERE rowid = ?1",
            params![memory.id, memory.content, memory.pinned],
        )?;
        Ok(())
    }

    /// Removes a fact.
    pub fn delete_memory(&self, id: i64) -> rusqlite::Result<()> {
        self.lock()
            .execute("DELETE FROM memories WHERE rowid = ?1", params![id])?;
        Ok(())
    }

    /// Returns the facts that contain any word of `query`, best matches first.
    pub fn search_memories(&self, query: &str) -> rusqlite::Result<Vec<Memory>> {
        let terms: Vec<String> = query
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word: &&str| !word.is_empty())
            .map(|word: &str| format!("\"{word}\"*"))
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT rowid, content, pinned FROM memories
             WHERE memories MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        statement
            .query_map(params![terms.join(" OR "), MAX_MEMORIES], read_memory)?
            .collect()
    }

    /// Returns the most recent facts that every conversation must know.
    pub fn pinned_memories(&self) -> rusqlite::Result<Vec<Memory>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT rowid, content, pinned FROM memories
             WHERE pinned ORDER BY rowid DESC LIMIT ?1",
        )?;
        statement
            .query_map(params![MAX_MEMORIES], read_memory)?
            .collect()
    }

    /// Schedules a reminder and returns its identifier.
    pub fn add_reminder(&self, content: &str, due_at: &str) -> rusqlite::Result<i64> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO reminders (content, due_at, state) VALUES (?1, ?2, ?3)",
            params![content, due_at, ReminderState::Pending.as_str()],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Returns the reminder with the given identifier if it is still pending.
    pub fn pending_reminder(&self, id: i64) -> rusqlite::Result<Option<Reminder>> {
        self.lock()
            .query_row(
                "SELECT id, content, due_at FROM reminders WHERE id = ?1 AND state = ?2",
                params![id, ReminderState::Pending.as_str()],
                read_reminder,
            )
            .optional()
    }

    /// Returns the reminders that have not been delivered or cancelled.
    pub fn pending_reminders(&self) -> rusqlite::Result<Vec<Reminder>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, content, due_at FROM reminders WHERE state = ?1 ORDER BY due_at",
        )?;
        statement
            .query_map(params![ReminderState::Pending.as_str()], read_reminder)?
            .collect()
    }

    /// Changes the lifecycle state of a reminder.
    pub fn set_reminder_state(&self, id: i64, state: ReminderState) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE reminders SET state = ?1 WHERE id = ?2",
            params![state.as_str(), id],
        )?;
        Ok(())
    }

    /// Returns the reminders that are due and marks them as delivered.
    pub fn take_due_reminders(&self) -> rusqlite::Result<Vec<Reminder>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "UPDATE reminders SET state = ?1
             WHERE state = ?2 AND due_at <= strftime('%Y-%m-%d %H:%M', 'now', 'localtime')
             RETURNING id, content, due_at",
        )?;
        statement
            .query_map(
                params![
                    ReminderState::Delivered.as_str(),
                    ReminderState::Pending.as_str()
                ],
                read_reminder,
            )?
            .collect()
    }

    /// First moment after now that falls at `time` on one of the `days`.
    pub fn next_run(&self, time: &str, days: u8) -> rusqlite::Result<String> {
        self.lock().query_row(
            "WITH RECURSIVE ahead(offset) AS (
                SELECT 0 UNION ALL SELECT offset + 1 FROM ahead WHERE offset < 7
            ),
            candidates AS (
                SELECT date('now', 'localtime', '+' || offset || ' days') || ' ' || ?1 AS moment
                FROM ahead
            )
            SELECT moment FROM candidates
            WHERE moment > strftime('%Y-%m-%d %H:%M', 'now', 'localtime')
                AND (?2 >> ((CAST(strftime('%w', moment) AS INTEGER) + 6) % 7)) & 1
            ORDER BY moment LIMIT 1",
            params![time, days],
            |row: &Row<'_>| row.get(0),
        )
    }

    /// Schedules a routine from its next occurrence and returns its identifier.
    pub fn add_routine(&self, prompt: &str, time: &str, days: u8) -> rusqlite::Result<i64> {
        let next_run: String = self.next_run(time, days)?;
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO routines (prompt, time, days, next_run) VALUES (?1, ?2, ?3, ?4)",
            params![prompt, time, days, next_run],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Puts back a deleted routine under its previous identifier.
    pub fn restore_routine(&self, routine: &Routine) -> rusqlite::Result<()> {
        self.lock().execute(
            "INSERT INTO routines (id, prompt, time, days, next_run, enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                routine.id,
                routine.prompt,
                routine.time,
                routine.days,
                routine.next_run,
                routine.enabled
            ],
        )?;
        Ok(())
    }

    /// Returns the routine with the given identifier.
    pub fn routine(&self, id: i64) -> rusqlite::Result<Option<Routine>> {
        self.lock()
            .query_row(
                "SELECT id, prompt, time, days, next_run, enabled FROM routines WHERE id = ?1",
                params![id],
                read_routine,
            )
            .optional()
    }

    /// Returns every routine, ordered by its time of day.
    pub fn routines(&self) -> rusqlite::Result<Vec<Routine>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, prompt, time, days, next_run, enabled FROM routines ORDER BY time, id",
        )?;
        statement.query_map((), read_routine)?.collect()
    }

    /// Returns the enabled routine that has waited the longest among those that are due.
    pub fn due_routine(&self) -> rusqlite::Result<Option<Routine>> {
        self.lock()
            .query_row(
                "SELECT id, prompt, time, days, next_run, enabled FROM routines
                 WHERE enabled AND next_run <= strftime('%Y-%m-%d %H:%M', 'now', 'localtime')
                 ORDER BY next_run LIMIT 1",
                (),
                read_routine,
            )
            .optional()
    }

    /// Turns a routine on or off. Turning it on counts from now, so that nothing missed
    /// while it was off runs.
    pub fn set_routine_enabled(&self, id: i64, enabled: bool) -> rusqlite::Result<()> {
        if enabled {
            self.schedule_next_run(id)?;
        }
        self.lock().execute(
            "UPDATE routines SET enabled = ?2 WHERE id = ?1",
            params![id, enabled],
        )?;
        Ok(())
    }

    /// Moves a routine to its next occurrence after now.
    pub fn schedule_next_run(&self, id: i64) -> rusqlite::Result<()> {
        let Some(routine) = self.routine(id)? else {
            return Ok(());
        };
        let next_run: String = self.next_run(&routine.time, routine.days)?;
        self.lock().execute(
            "UPDATE routines SET next_run = ?2 WHERE id = ?1",
            params![id, next_run],
        )?;
        Ok(())
    }

    /// Removes a routine.
    pub fn delete_routine(&self, id: i64) -> rusqlite::Result<()> {
        self.lock()
            .execute("DELETE FROM routines WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Appends an encoded change to the journal.
    pub fn push_change(&self, change: &str) -> rusqlite::Result<()> {
        self.lock()
            .execute("INSERT INTO changes (change) VALUES (?1)", params![change])?;
        Ok(())
    }

    /// Returns the newest change that has not been undone.
    pub fn last_change(&self) -> rusqlite::Result<Option<(i64, String)>> {
        self.lock()
            .query_row(
                "SELECT id, change FROM changes WHERE NOT undone ORDER BY id DESC LIMIT 1",
                (),
                |row: &Row<'_>| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
    }

    /// Removes a change from the undo history without deleting it.
    pub fn mark_undone(&self, id: i64) -> rusqlite::Result<()> {
        self.lock()
            .execute("UPDATE changes SET undone = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Saves a new chat and returns its identifier.
    pub fn add_chat(&self, title: &str, content: &str) -> rusqlite::Result<i64> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO chats (title, content, updated_at)
             VALUES (?1, ?2, datetime('now', 'localtime'))",
            params![title, content],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Replaces the content of a saved chat.
    pub fn update_chat(&self, id: i64, content: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE chats SET content = ?2, updated_at = datetime('now', 'localtime')
             WHERE id = ?1",
            params![id, content],
        )?;
        Ok(())
    }

    /// Changes the title of a saved chat.
    pub fn rename_chat(&self, id: i64, title: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE chats SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        Ok(())
    }

    /// Returns the content of a saved chat.
    pub fn chat(&self, id: i64) -> rusqlite::Result<Option<String>> {
        self.lock()
            .query_row(
                "SELECT content FROM chats WHERE id = ?1",
                params![id],
                |row: &Row<'_>| row.get(0),
            )
            .optional()
    }

    /// Returns every saved chat, the latest used first.
    pub fn chats(&self) -> rusqlite::Result<Vec<ChatSummary>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, title, date(updated_at),
                    CAST(julianday(date('now', 'localtime')) - julianday(date(updated_at)) AS INTEGER)
             FROM chats ORDER BY updated_at DESC, id DESC",
        )?;
        statement
            .query_map((), |row: &Row<'_>| {
                Ok(ChatSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    date: row.get(2)?,
                    age: row.get(3)?,
                })
            })?
            .collect()
    }

    /// Removes a saved chat.
    pub fn delete_chat(&self, id: i64) -> rusqlite::Result<()> {
        self.lock()
            .execute("DELETE FROM chats WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Erases every fact and saved chat, along with the undo history that could bring a fact back.
    pub fn erase_memories(&self) -> rusqlite::Result<()> {
        self.lock().execute_batch(
            "PRAGMA secure_delete = ON;
            DELETE FROM memories;
            INSERT INTO memories (memories) VALUES ('optimize');
            DELETE FROM changes WHERE change LIKE '{\"Memory%';
            DELETE FROM chats;
            VACUUM;",
        )
    }

    /// Erases every fact, reminder, routine and entry of the undo history.
    pub fn erase_all(&self) -> rusqlite::Result<()> {
        self.erase_memories()?;
        self.lock().execute_batch(
            "DELETE FROM reminders;
            DELETE FROM routines;
            DELETE FROM changes;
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

/// Builds a memory from a `rowid, content, pinned` row.
fn read_memory(row: &Row<'_>) -> rusqlite::Result<Memory> {
    Ok(Memory {
        id: row.get(0)?,
        content: row.get(1)?,
        pinned: row.get(2)?,
    })
}

/// Builds a reminder from an `id, content, due_at` row.
fn read_reminder(row: &Row<'_>) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: row.get(0)?,
        content: row.get(1)?,
        due_at: row.get(2)?,
    })
}

/// Builds a routine from an `id, prompt, time, days, next_run, enabled` row.
fn read_routine(row: &Row<'_>) -> rusqlite::Result<Routine> {
    Ok(Routine {
        id: row.get(0)?,
        prompt: row.get(1)?,
        time: row.get(2)?,
        days: row.get(3)?,
        next_run: row.get(4)?,
        enabled: row.get(5)?,
    })
}
