//! Persistent memories, reminders, tasks, events and the journal of reversible changes, stored in SQLite.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::calendar::{Event, Repeat};
use crate::routine::{self, Routine};
use crate::transcript::{Author, Transcript};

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

/// Something to do, with the local time at which it is due if it has one.
#[derive(Serialize, Deserialize)]
pub struct Task {
    pub id: i64,
    pub content: String,
    pub due_at: Option<String>,
    pub done: bool,
}

/// A saved chat as the history lists it. `age` counts the days since `date`.
pub struct ChatSummary {
    pub id: i64,
    pub title: String,
    pub date: String,
    pub age: i64,
    pub pinned: bool,
}

/// A saved chat as fish memory reads it.
pub struct PastChat {
    pub title: String,
    pub date: String,
    pub content: String,
}

/// A chat that was just deleted, kept in memory so that it can be put back.
struct DeletedChat {
    title: String,
    content: String,
    updated_at: String,
    folder: Option<String>,
    pinned: bool,
}

/// Handle to the assistant database.
pub struct Store {
    connection: Mutex<Connection>,
    deleted_chats: Mutex<Vec<DeletedChat>>,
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
            CREATE TABLE IF NOT EXISTS tasks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                content TEXT NOT NULL,
                due_at TEXT,
                done INTEGER NOT NULL DEFAULT 0,
                notified INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                place TEXT NOT NULL,
                starts TEXT NOT NULL,
                ends TEXT NOT NULL,
                repeat TEXT NOT NULL,
                days INTEGER NOT NULL,
                until TEXT,
                alert INTEGER,
                next_alert TEXT,
                skipped TEXT NOT NULL DEFAULT '',
                every INTEGER NOT NULL DEFAULT 1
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
        add_chat_folders(&connection)?;
        add_chat_pins(&connection)?;
        add_routine_runs(&connection)?;
        add_event_skips(&connection)?;
        add_event_intervals(&connection)?;
        let store: Self = Self {
            connection: Mutex::new(connection),
            deleted_chats: Mutex::new(Vec::new()),
        };
        store.make_whole_days()?;
        Ok(store)
    }

    /// Rewrites the events saved from midnight to 23:59 as lasting all day, so that they
    /// are not announced the night before.
    fn make_whole_days(&self) -> rusqlite::Result<()> {
        for event in self.events()? {
            let whole: bool =
                event.start_time() == Some("00:00") && event.end_time() == Some("23:59");
            if whole && let Ok(event) = event.checked() {
                self.update_event(&event)?;
            }
        }
        Ok(())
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

    /// Makes a delivered reminder pending again, due at `due_at`.
    pub fn postpone_reminder(&self, id: i64, due_at: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE reminders SET due_at = ?2, state = ?3 WHERE id = ?1 AND state = ?4",
            params![
                id,
                due_at,
                ReminderState::Pending.as_str(),
                ReminderState::Delivered.as_str()
            ],
        )?;
        Ok(())
    }

    /// Returns every reminder that was not cancelled, with whether it was delivered.
    pub fn reminders(&self) -> rusqlite::Result<Vec<(Reminder, bool)>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, content, due_at, state = ?2 FROM reminders
             WHERE state != ?1 ORDER BY due_at",
        )?;
        statement
            .query_map(
                params![
                    ReminderState::Cancelled.as_str(),
                    ReminderState::Delivered.as_str()
                ],
                |row: &Row<'_>| Ok((read_reminder(row)?, row.get(3)?)),
            )?
            .collect()
    }

    /// Rewrites a reminder, which becomes pending again.
    pub fn update_reminder(&self, id: i64, content: &str, due_at: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE reminders SET content = ?2, due_at = ?3, state = ?4 WHERE id = ?1",
            params![id, content, due_at, ReminderState::Pending.as_str()],
        )?;
        Ok(())
    }

    /// Adds an event and returns its identifier.
    pub fn add_event(&self, event: &Event) -> rusqlite::Result<i64> {
        let next_alert: Option<String> = event.next_alert(&self.time_after(0)?);
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO events
                 (title, place, starts, ends, repeat, days, until, alert, next_alert, skipped, every)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                event.title,
                event.place,
                event.starts,
                event.ends,
                event.repeat.as_str(),
                event.days,
                event.until,
                event.alert,
                next_alert,
                event.skipped.join(","),
                event.every
            ],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Rewrites the event that has the identifier of `event`.
    pub fn update_event(&self, event: &Event) -> rusqlite::Result<()> {
        let next_alert: Option<String> = event.next_alert(&self.time_after(0)?);
        self.lock().execute(
            "UPDATE events SET title = ?2, place = ?3, starts = ?4, ends = ?5, repeat = ?6,
                 days = ?7, until = ?8, alert = ?9, next_alert = ?10, skipped = ?11,
                 every = ?12
             WHERE id = ?1",
            params![
                event.id,
                event.title,
                event.place,
                event.starts,
                event.ends,
                event.repeat.as_str(),
                event.days,
                event.until,
                event.alert,
                next_alert,
                event.skipped.join(","),
                event.every
            ],
        )?;
        Ok(())
    }

    /// Puts back a deleted event under its previous identifier.
    pub fn restore_event(&self, event: &Event) -> rusqlite::Result<()> {
        self.lock().execute(
            "INSERT INTO events (id, title, place, starts, ends, repeat, days)
             VALUES (?1, '', '', '', '', '', 0)",
            params![event.id],
        )?;
        self.update_event(event)
    }

    /// Returns the event with the given identifier.
    pub fn event(&self, id: i64) -> rusqlite::Result<Option<Event>> {
        self.lock()
            .query_row(
                "SELECT id, title, place, starts, ends, repeat, days, until, alert, skipped, every
                 FROM events WHERE id = ?1",
                params![id],
                read_event,
            )
            .optional()
    }

    /// Returns every event, ordered by its first start.
    pub fn events(&self) -> rusqlite::Result<Vec<Event>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, title, place, starts, ends, repeat, days, until, alert, skipped, every
             FROM events ORDER BY starts, id",
        )?;
        statement.query_map((), read_event)?.collect()
    }

    /// Returns the events whose announcement is due and schedules their next one.
    pub fn take_due_events(&self) -> rusqlite::Result<Vec<Event>> {
        let now: String = self.time_after(0)?;
        let due: Vec<Event> = {
            let connection: MutexGuard<'_, Connection> = self.lock();
            let mut statement: rusqlite::Statement<'_> = connection.prepare(
                "SELECT id, title, place, starts, ends, repeat, days, until, alert, skipped, every
                 FROM events WHERE next_alert <= ?1",
            )?;
            statement
                .query_map(params![now], read_event)?
                .collect::<rusqlite::Result<Vec<Event>>>()?
        };
        for event in &due {
            self.lock().execute(
                "UPDATE events SET next_alert = ?2 WHERE id = ?1",
                params![event.id, event.next_alert(&now)],
            )?;
        }
        Ok(due)
    }

    /// Announces an event again at `moment`.
    pub fn postpone_event(&self, id: i64, moment: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE events SET next_alert = ?2 WHERE id = ?1",
            params![id, moment],
        )?;
        Ok(())
    }

    /// Removes an event with all its occurrences.
    pub fn delete_event(&self, id: i64) -> rusqlite::Result<()> {
        self.lock()
            .execute("DELETE FROM events WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Adds a task and returns its identifier.
    pub fn add_task(&self, content: &str, due_at: Option<&str>) -> rusqlite::Result<i64> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO tasks (content, due_at) VALUES (?1, ?2)",
            params![content, due_at],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Puts back a deleted task under its previous identifier, without notifying a
    /// time that has already passed.
    pub fn restore_task(&self, task: &Task) -> rusqlite::Result<()> {
        self.lock().execute(
            "INSERT INTO tasks (id, content, due_at, done, notified)
             VALUES (?1, ?2, ?3, ?4,
                     IFNULL(?3 <= strftime('%Y-%m-%d %H:%M', 'now', 'localtime'), 0))",
            params![task.id, task.content, task.due_at, task.done],
        )?;
        Ok(())
    }

    /// Returns the task with the given identifier.
    pub fn task(&self, id: i64) -> rusqlite::Result<Option<Task>> {
        self.lock()
            .query_row(
                "SELECT id, content, due_at, done FROM tasks WHERE id = ?1",
                params![id],
                read_task,
            )
            .optional()
    }

    /// Returns every task: the open ones first, the soonest due ahead of the rest.
    pub fn tasks(&self) -> rusqlite::Result<Vec<Task>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, content, due_at, done FROM tasks
             ORDER BY done, due_at IS NULL, due_at, id DESC",
        )?;
        statement.query_map((), read_task)?.collect()
    }

    /// Marks a task as completed or open again.
    pub fn set_task_done(&self, id: i64, done: bool) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE tasks SET done = ?2 WHERE id = ?1",
            params![id, done],
        )?;
        Ok(())
    }

    /// Rewrites a task, which is notified again only if its time is still ahead.
    pub fn update_task(
        &self,
        id: i64,
        content: &str,
        due_at: Option<&str>,
    ) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE tasks SET content = ?2, due_at = ?3,
                 notified = IFNULL(?3 <= strftime('%Y-%m-%d %H:%M', 'now', 'localtime'), 0)
             WHERE id = ?1",
            params![id, content, due_at],
        )?;
        Ok(())
    }

    /// Moves the due time of an open task, which will be notified again.
    pub fn postpone_task(&self, id: i64, due_at: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE tasks SET due_at = ?2, notified = 0 WHERE id = ?1 AND NOT done",
            params![id, due_at],
        )?;
        Ok(())
    }

    /// Returns the open tasks that are due and marks them as notified.
    pub fn take_due_tasks(&self) -> rusqlite::Result<Vec<Task>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "UPDATE tasks SET notified = 1
             WHERE NOT done AND NOT notified AND length(due_at) > 10
                 AND due_at <= strftime('%Y-%m-%d %H:%M', 'now', 'localtime')
             RETURNING id, content, due_at, done",
        )?;
        statement.query_map((), read_task)?.collect()
    }

    /// Removes a task.
    pub fn delete_task(&self, id: i64) -> rusqlite::Result<()> {
        self.lock()
            .execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// First moment after now that falls at `time` on one of the `days`, or
    /// [`routine::NEVER`] if `time` is an event.
    pub fn next_run(&self, time: &str, days: u8) -> rusqlite::Result<String> {
        if routine::EVENTS.contains(&time) {
            return Ok(routine::NEVER.to_string());
        }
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
    pub fn add_routine(
        &self,
        prompt: &str,
        time: &str,
        days: u8,
        runs: bool,
    ) -> rusqlite::Result<i64> {
        let next_run: String = self.next_run(time, days)?;
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO routines (prompt, time, days, next_run, runs)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![prompt, time, days, next_run, runs],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Puts back a deleted routine under its previous identifier.
    pub fn restore_routine(&self, routine: &Routine) -> rusqlite::Result<()> {
        self.lock().execute(
            "INSERT INTO routines (id, prompt, time, days, next_run, enabled, runs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                routine.id,
                routine.prompt,
                routine.time,
                routine.days,
                routine.next_run,
                routine.enabled,
                routine.runs
            ],
        )?;
        Ok(())
    }

    /// Returns the routine with the given identifier.
    pub fn routine(&self, id: i64) -> rusqlite::Result<Option<Routine>> {
        self.lock()
            .query_row(
                "SELECT id, prompt, time, days, next_run, enabled, runs FROM routines WHERE id = ?1",
                params![id],
                read_routine,
            )
            .optional()
    }

    /// Sets whether a routine is carried out or only shown.
    pub fn set_routine_runs(&self, id: i64, runs: bool) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE routines SET runs = ?2 WHERE id = ?1",
            params![id, runs],
        )?;
        Ok(())
    }

    /// Returns every routine, ordered by its time of day.
    pub fn routines(&self) -> rusqlite::Result<Vec<Routine>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, prompt, time, days, next_run, enabled, runs FROM routines ORDER BY time, id",
        )?;
        statement.query_map((), read_routine)?.collect()
    }

    /// Returns the enabled routine that has waited the longest among those that are due.
    pub fn due_routine(&self) -> rusqlite::Result<Option<Routine>> {
        self.lock()
            .query_row(
                "SELECT id, prompt, time, days, next_run, enabled, runs FROM routines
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
    pub fn add_chat(&self, title: &str, folder: &str, content: &str) -> rusqlite::Result<i64> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        connection.execute(
            "INSERT INTO chats (title, folder, content, updated_at)
             VALUES (?1, ?2, ?3, datetime('now', 'localtime'))",
            params![title, folder, content],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Replaces the content of a saved chat. One saved without a folder is filed under
    /// `folder`, where it goes on.
    pub fn update_chat(&self, id: i64, folder: &str, content: &str) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE chats SET content = ?3, folder = IFNULL(folder, ?2),
                 updated_at = datetime('now', 'localtime')
             WHERE id = ?1",
            params![id, folder, content],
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

    /// Returns the chats of a folder other than `current`, the latest used first. With
    /// `unfiled`, those saved before chats had a folder count too.
    pub fn chats_in(
        &self,
        folder: &str,
        unfiled: bool,
        current: Option<i64>,
    ) -> rusqlite::Result<Vec<PastChat>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT title, date(updated_at), content FROM chats
             WHERE (folder = ?1 COLLATE NOCASE OR (?2 AND folder IS NULL)) AND id IS NOT ?3
             ORDER BY updated_at DESC, id DESC",
        )?;
        statement
            .query_map(params![folder, unfiled, current], |row: &Row<'_>| {
                Ok(PastChat {
                    title: row.get(0)?,
                    date: row.get(1)?,
                    content: row.get(2)?,
                })
            })?
            .collect()
    }

    /// Returns the folders where chats were saved, the latest used first.
    pub fn chat_folders(&self) -> rusqlite::Result<Vec<String>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT folder FROM chats WHERE folder IS NOT NULL
             GROUP BY folder ORDER BY MAX(updated_at) DESC",
        )?;
        statement
            .query_map((), |row: &Row<'_>| row.get(0))?
            .collect()
    }

    /// Number of saved chats.
    pub fn chat_count(&self) -> rusqlite::Result<usize> {
        self.lock()
            .query_row("SELECT COUNT(*) FROM chats", (), |row: &Row<'_>| {
                row.get::<_, i64>(0)
            })
            .map(|count: i64| usize::try_from(count).unwrap_or_default())
    }

    /// Keeps a chat at the top of the history, or lets it back to its place.
    pub fn set_chat_pinned(&self, id: i64, pinned: bool) -> rusqlite::Result<()> {
        self.lock().execute(
            "UPDATE chats SET pinned = ?2 WHERE id = ?1",
            params![id, pinned],
        )?;
        Ok(())
    }

    /// Returns every saved chat, the latest used first.
    pub fn chats(&self) -> rusqlite::Result<Vec<ChatSummary>> {
        let connection: MutexGuard<'_, Connection> = self.lock();
        let mut statement: rusqlite::Statement<'_> = connection.prepare(
            "SELECT id, title, date(updated_at),
                    CAST(julianday(date('now', 'localtime')) - julianday(date(updated_at)) AS INTEGER),
                    pinned
             FROM chats ORDER BY updated_at DESC, id DESC",
        )?;
        statement
            .query_map((), |row: &Row<'_>| {
                Ok(ChatSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    date: row.get(2)?,
                    age: row.get(3)?,
                    pinned: row.get(4)?,
                })
            })?
            .collect()
    }

    /// Returns the saved chats whose title or messages contain `query`, without regard to
    /// case or accents, the pinned ones and then the latest used first. An empty query returns
    /// all of them.
    pub fn search_chats(&self, query: &str) -> rusqlite::Result<Vec<ChatSummary>> {
        let needle: String = fold(query.trim());
        let mut found: Vec<ChatSummary> = Vec::new();
        for chat in self.chats()? {
            let matches: bool = needle.is_empty()
                || fold(&chat.title).contains(&needle)
                || self
                    .chat(chat.id)?
                    .is_some_and(|content: String| was_said(&content, &needle));
            if matches {
                found.push(chat);
            }
        }
        found.sort_by_key(|chat: &ChatSummary| !chat.pinned);
        Ok(found)
    }

    /// Removes saved chats, which `restore_chats` can put back until others are removed.
    pub fn delete_chats(&self, ids: &[i64]) -> rusqlite::Result<()> {
        let mut connection: MutexGuard<'_, Connection> = self.lock();
        let transaction: Transaction<'_> = connection.transaction()?;
        let mut deleted: Vec<DeletedChat> = Vec::new();
        for id in ids {
            let chat: Option<DeletedChat> = transaction
                .query_row(
                    "SELECT title, content, updated_at, folder, pinned FROM chats WHERE id = ?1",
                    params![id],
                    |row: &Row<'_>| {
                        Ok(DeletedChat {
                            title: row.get(0)?,
                            content: row.get(1)?,
                            updated_at: row.get(2)?,
                            folder: row.get(3)?,
                            pinned: row.get(4)?,
                        })
                    },
                )
                .optional()?;
            transaction.execute("DELETE FROM chats WHERE id = ?1", params![id])?;
            deleted.extend(chat);
        }
        transaction.commit()?;
        *self.lock_deleted() = deleted;
        Ok(())
    }

    /// Titles of the chats that can be put back.
    pub fn deleted_chat_titles(&self) -> Vec<String> {
        self.lock_deleted()
            .iter()
            .map(|chat: &DeletedChat| chat.title.clone())
            .collect()
    }

    /// Puts back the chats deleted last, with the dates they had.
    pub fn restore_chats(&self) -> rusqlite::Result<()> {
        let mut deleted: MutexGuard<'_, Vec<DeletedChat>> = self.lock_deleted();
        let mut connection: MutexGuard<'_, Connection> = self.lock();
        let transaction: Transaction<'_> = connection.transaction()?;
        for chat in deleted.iter() {
            transaction.execute(
                "INSERT INTO chats (title, content, updated_at, folder, pinned)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    chat.title,
                    chat.content,
                    chat.updated_at,
                    chat.folder,
                    chat.pinned
                ],
            )?;
        }
        transaction.commit()?;
        deleted.clear();
        Ok(())
    }

    /// Erases every fact and saved chat, along with the undo history that could bring a fact back.
    pub fn erase_memories(&self) -> rusqlite::Result<()> {
        self.lock_deleted().clear();
        self.lock().execute_batch(
            "PRAGMA secure_delete = ON;
            DELETE FROM memories;
            INSERT INTO memories (memories) VALUES ('optimize');
            DELETE FROM changes WHERE change LIKE '{\"Memory%';
            DELETE FROM chats;
            VACUUM;",
        )
    }

    /// Erases every fact, reminder, task, event, routine and entry of the undo history.
    pub fn erase_all(&self) -> rusqlite::Result<()> {
        self.erase_memories()?;
        self.lock().execute_batch(
            "DELETE FROM reminders;
            DELETE FROM tasks;
            DELETE FROM events;
            DELETE FROM routines;
            DELETE FROM changes;
            VACUUM;",
        )
    }

    /// Locks the deleted chat, which stays usable even if another holder panicked.
    fn lock_deleted(&self) -> MutexGuard<'_, Vec<DeletedChat>> {
        self.deleted_chats.lock().unwrap_or_else(
            |poisoned: PoisonError<MutexGuard<'_, Vec<DeletedChat>>>| poisoned.into_inner(),
        )
    }

    /// Locks the connection, which stays usable even if another holder panicked.
    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(
            |poisoned: PoisonError<MutexGuard<'_, Connection>>| poisoned.into_inner(),
        )
    }
}

/// Adds the folder of each chat to a database created before chats had one.
fn add_chat_folders(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('chats') WHERE name = 'folder'",
        (),
        |row: &Row<'_>| row.get(0),
    )?;
    if !present {
        connection.execute("ALTER TABLE chats ADD COLUMN folder TEXT", ())?;
    }
    Ok(())
}

/// Adds the pin of each chat to a database created before chats could be pinned.
fn add_chat_pins(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('chats') WHERE name = 'pinned'",
        (),
        |row: &Row<'_>| row.get(0),
    )?;
    if !present {
        connection.execute(
            "ALTER TABLE chats ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
            (),
        )?;
    }
    Ok(())
}

/// Adds whether each routine is carried out to a database created when they only notified.
fn add_routine_runs(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('routines') WHERE name = 'runs'",
        (),
        |row: &Row<'_>| row.get(0),
    )?;
    if !present {
        connection.execute(
            "ALTER TABLE routines ADD COLUMN runs INTEGER NOT NULL DEFAULT 0",
            (),
        )?;
    }
    Ok(())
}

/// Adds the skipped days to a database created before repetitions could be skipped.
fn add_event_skips(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('events') WHERE name = 'skipped'",
        (),
        |row: &Row<'_>| row.get(0),
    )?;
    if !present {
        connection.execute(
            "ALTER TABLE events ADD COLUMN skipped TEXT NOT NULL DEFAULT ''",
            (),
        )?;
    }
    Ok(())
}

/// Adds the interval to a database created before events could repeat every so often.
fn add_event_intervals(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('events') WHERE name = 'every'",
        (),
        |row: &Row<'_>| row.get(0),
    )?;
    if !present {
        connection.execute(
            "ALTER TABLE events ADD COLUMN every INTEGER NOT NULL DEFAULT 1",
            (),
        )?;
    }
    Ok(())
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

/// Builds an event from an `id, title, place, starts, ends, repeat, days, until, alert,
/// skipped, every` row.
fn read_event(row: &Row<'_>) -> rusqlite::Result<Event> {
    let repeat: String = row.get(5)?;
    let skipped: String = row.get(9)?;
    Ok(Event {
        id: row.get(0)?,
        title: row.get(1)?,
        place: row.get(2)?,
        starts: row.get(3)?,
        ends: row.get(4)?,
        repeat: Repeat::parse(&repeat).unwrap_or_default(),
        every: row.get(10)?,
        days: row.get(6)?,
        until: row.get(7)?,
        alert: row.get(8)?,
        skipped: skipped
            .split(',')
            .filter(|date: &&str| !date.is_empty())
            .map(str::to_string)
            .collect(),
    })
}

/// Builds a task from an `id, content, due_at, done` row.
fn read_task(row: &Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        content: row.get(1)?,
        due_at: row.get(2)?,
        done: row.get(3)?,
    })
}

/// Builds a routine from an `id, prompt, time, days, next_run, enabled, runs` row.
fn read_routine(row: &Row<'_>) -> rusqlite::Result<Routine> {
    Ok(Routine {
        id: row.get(0)?,
        prompt: row.get(1)?,
        time: row.get(2)?,
        days: row.get(3)?,
        next_run: row.get(4)?,
        enabled: row.get(5)?,
        runs: row.get(6)?,
    })
}

/// The text in lower case and without the accents of Spanish, as searches compare it.
pub fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|letter: char| match letter {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            other => other,
        })
        .collect()
}

/// Whether the user or Koi said the folded `needle` in a saved chat. What tools reported
/// is left out.
fn was_said(content: &str, needle: &str) -> bool {
    serde_json::from_str::<Transcript>(content).is_ok_and(|transcript: Transcript| {
        transcript
            .lines
            .iter()
            .any(|line: &crate::transcript::Line| {
                line.author != Author::Tool && fold(&line.text).contains(needle)
            })
    })
}
