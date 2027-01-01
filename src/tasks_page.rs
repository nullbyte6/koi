//! Saves the tasks written in the calendar.

use koi::calendar;
use koi::store::Store;

/// Adds the task, or rewrites the one with that identifier. Its date may be left empty and
/// its time left out.
pub fn save(store: &Store, id: i64, content: &str, due: &str) -> Result<(), String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    if content.trim().is_empty() {
        return Err("Write what to do".to_string());
    }
    let due_at: Option<String> = match due.trim() {
        "" => None,
        given => Some(calendar::parse_when(given)?),
    };
    if id == 0 {
        store
            .add_task(content.trim(), due_at.as_deref())
            .map_err(database)?;
    } else {
        store
            .update_task(id, content.trim(), due_at.as_deref())
            .map_err(database)?;
    }
    Ok(())
}
