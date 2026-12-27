//! Journal of reversible changes and how each one is reverted.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::store::{Memory, ReminderState, Store};

/// A change made by a tool, with what is needed to revert it.
#[derive(Serialize, Deserialize)]
pub enum Change {
    FileWritten {
        path: PathBuf,
        backup: Option<PathBuf>,
        content: String,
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
}

/// Adds a change to the journal.
pub fn record(store: &Store, change: &Change) -> Result<(), String> {
    let encoded: String =
        serde_json::to_string(change).map_err(|error: serde_json::Error| error.to_string())?;
    store
        .push_change(&encoded)
        .map_err(|error: rusqlite::Error| error.to_string())
}

/// Whether there is something to revert.
pub fn is_available(store: &Store) -> bool {
    matches!(store.last_change(), Ok(Some(_)))
}

/// Reverts the newest change and describes what was done.
///
/// A file edited after the change is left untouched and the entry is discarded.
pub fn undo_last(store: &Store, backups: &Path) -> Result<String, String> {
    let (entry, encoded): (i64, String) = store
        .last_change()
        .map_err(|error: rusqlite::Error| error.to_string())?
        .ok_or_else(|| "no hay nada que deshacer".to_string())?;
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
        Change::MemoryAdded { id } => {
            store.delete_memory(id).map_err(database)?;
            Ok(format!("Recuerdo n.º {id} eliminado"))
        }
        Change::MemoryRemoved {
            id,
            content,
            pinned,
        } => {
            let summary: String = format!("Recuerdo restaurado: {content}");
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
            Ok(format!("Recordatorio n.º {id} cancelado"))
        }
        Change::ReminderCancelled { id } => {
            store
                .set_reminder_state(id, ReminderState::Pending)
                .map_err(database)?;
            Ok(format!("Recordatorio n.º {id} reactivado"))
        }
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
            "No se deshizo {name}: el archivo cambió después y se deja como está"
        ));
    }
    let io = |error: std::io::Error| -> String { error.to_string() };
    match backup {
        Some(previous) => {
            fs::copy(previous, path).map_err(io)?;
            Ok(format!("Restaurada la versión anterior de {name}"))
        }
        None => {
            back_up(path, backups).map_err(io)?;
            fs::remove_file(path).map_err(io)?;
            Ok(format!("Eliminado {name}, que se acababa de crear"))
        }
    }
}
