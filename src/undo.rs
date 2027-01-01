//! Journal of reversible changes and how each one is reverted.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::calendar::Event;
use crate::routine::Routine;
use crate::store::{Memory, ReminderState, Store, Task};

/// A change made by a tool, with what is needed to revert it.
#[derive(Serialize, Deserialize)]
pub enum Change {
    FileWritten {
        path: PathBuf,
        backup: Option<PathBuf>,
        content: String,
    },
    FileDeleted {
        path: PathBuf,
        backup: PathBuf,
    },
    FileMoved {
        from: PathBuf,
        to: PathBuf,
    },
    MemoryAdded {
        id: i64,
    },
    MemoryRemoved {
        id: i64,
        content: String,
        pinned: bool,
    },
    ReminderAdded {
        id: i64,
    },
    ReminderCancelled {
        id: i64,
    },
    TaskAdded {
        id: i64,
    },
    TaskCompleted {
        id: i64,
    },
    TaskRemoved {
        task: Task,
    },
    EventAdded {
        id: i64,
    },
    EventRemoved {
        event: Event,
    },
    EventSkipped {
        event: Event,
    },
    RoutineAdded {
        id: i64,
    },
    RoutineRemoved {
        routine: Routine,
    },
}

/// Adds a change to the journal.
pub fn record(store: &Store, change: &Change) -> Result<(), String> {
    let encoded: String =
        serde_json::to_string(change).map_err(|error: serde_json::Error| error.to_string())?;
    store
        .push_change(&encoded)
        .map_err(|error: rusqlite::Error| error.to_string())
}

/// Reverts the newest change and describes what was done.
///
/// A file edited after the change is left untouched and the entry is discarded.
pub fn undo_last(store: &Store, backups: &Path) -> Result<String, String> {
    let (entry, encoded): (i64, String) = store
        .last_change()
        .map_err(|error: rusqlite::Error| error.to_string())?
        .ok_or_else(|| "there is nothing to undo".to_string())?;
    let change: Change =
        serde_json::from_str(&encoded).map_err(|error: serde_json::Error| error.to_string())?;
    let summary: String = revert(store, backups, change)?;
    store
        .mark_undone(entry)
        .map_err(|error: rusqlite::Error| error.to_string())?;
    Ok(summary)
}

/// Copies a file into the backup folder under a timestamped name and returns the copy.
pub fn back_up(path: &Path, backups: &Path) -> std::io::Result<PathBuf> {
    let timestamp: u128 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let name: String = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let copy: PathBuf = backups.join(format!("{timestamp}-{name}"));
    fs::create_dir_all(backups)?;
    fs::copy(path, &copy)?;
    Ok(copy)
}

/// Applies the inverse of one change.
fn revert(store: &Store, backups: &Path, change: Change) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    match change {
        Change::FileWritten {
            path,
            backup,
            content,
        } => revert_file(&path, backup.as_deref(), &content, backups),
        Change::FileDeleted { path, backup } => restore_file(&path, &backup),
        Change::FileMoved { from, to } => move_back(&from, &to),
        Change::MemoryAdded { id } => {
            store.delete_memory(id).map_err(database)?;
            Ok(format!("Memory #{id} deleted"))
        }
        Change::MemoryRemoved {
            id,
            content,
            pinned,
        } => {
            let summary: String = format!("Memory restored: {content}");
            store
                .restore_memory(&Memory {
                    id,
                    content,
                    pinned,
                })
                .map_err(database)?;
            Ok(summary)
        }
        Change::ReminderAdded { id } => {
            store
                .set_reminder_state(id, ReminderState::Cancelled)
                .map_err(database)?;
            Ok(format!("Reminder #{id} cancelled"))
        }
        Change::ReminderCancelled { id } => {
            store
                .set_reminder_state(id, ReminderState::Pending)
                .map_err(database)?;
            Ok(format!("Reminder #{id} reactivated"))
        }
        Change::TaskAdded { id } => {
            store.delete_task(id).map_err(database)?;
            Ok(format!("Task #{id} deleted"))
        }
        Change::TaskCompleted { id } => {
            store.set_task_done(id, false).map_err(database)?;
            Ok(format!("Task #{id} open again"))
        }
        Change::TaskRemoved { task } => {
            store.restore_task(&task).map_err(database)?;
            Ok(format!("Task restored: {}", task.content))
        }
        Change::EventAdded { id } => {
            store.delete_event(id).map_err(database)?;
            Ok(format!("Event #{id} deleted"))
        }
        Change::EventRemoved { event } => {
            store.restore_event(&event).map_err(database)?;
            Ok(format!("Event restored: {}", event.title))
        }
        Change::EventSkipped { event } => {
            store.update_event(&event).map_err(database)?;
            Ok(format!("Repetition restored: {}", event.title))
        }
        Change::RoutineAdded { id } => {
            store.delete_routine(id).map_err(database)?;
            Ok(format!("Routine #{id} deleted"))
        }
        Change::RoutineRemoved { routine } => {
            store.restore_routine(&routine).map_err(database)?;
            Ok(format!("Routine restored: {}", routine.prompt))
        }
    }
}

/// Puts a deleted file back, unless another one has taken its place.
fn restore_file(path: &Path, backup: &Path) -> Result<String, String> {
    let name: String = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if path.exists() {
        return Ok(format!(
            "{name} was not restored: there is a new one in its place"
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error: std::io::Error| error.to_string())?;
    }
    fs::copy(backup, path).map_err(|error: std::io::Error| error.to_string())?;
    Ok(format!("Restored {name}"))
}

/// Moves a file without replacing another one, creating the folders that are missing. A new
/// name that only differs in case is not another file.
pub fn move_without_replacing(from: &Path, to: &Path) -> Result<(), String> {
    let io = |error: std::io::Error| -> String { error.to_string() };
    let same_file: bool = fs::canonicalize(from).ok() == fs::canonicalize(to).ok();
    if to.exists() && !same_file {
        return Err("there is already a file with that name".to_string());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    fs::rename(from, to).map_err(io)
}

/// Returns a moved file to where it was, unless it is gone or another one has taken its
/// place.
fn move_back(from: &Path, to: &Path) -> Result<String, String> {
    let name: String = from
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if !to.is_file() {
        return Ok(format!(
            "{name} was not moved back: it is no longer where it was left"
        ));
    }
    match move_without_replacing(to, from) {
        Ok(()) => Ok(format!("Moved {name} back")),
        Err(error) => Ok(format!("{name} was not moved back: {error}")),
    }
}

/// Restores the previous version of a file, or removes it if it did not exist.
///
/// A removed file is copied to the backup folder first.
fn revert_file(
    path: &Path,
    backup: Option<&Path>,
    written: &str,
    backups: &Path,
) -> Result<String, String> {
    let name: String = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let unchanged: bool = fs::read(path).is_ok_and(|bytes: Vec<u8>| bytes == written.as_bytes());
    if !unchanged {
        return Ok(format!(
            "{name} was not reverted: the file changed afterwards and was left as it is"
        ));
    }
    let io = |error: std::io::Error| -> String { error.to_string() };
    match backup {
        Some(previous) => {
            fs::copy(previous, path).map_err(io)?;
            Ok(format!("Restored the previous version of {name}"))
        }
        None => {
            back_up(path, backups).map_err(io)?;
            fs::remove_file(path).map_err(io)?;
            Ok(format!("Deleted {name}, which had just been created"))
        }
    }
}
