//! Marks a reply as liked or disliked.

use slint::{ComponentHandle, Model, ModelRc, Weak};

use crate::{AppWindow, ChatEntry};

/// Rates a reply when the user presses one of the buttons below it.
pub fn connect(window: &AppWindow) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_rate(move |row: i32, value: i32| {
        if let Some(window) = window_handle.upgrade() {
            rate(&window, row, value);
        }
    });
}

/// Gives the message at `row` the rating `value`, or takes it back if it already had it.
fn rate(window: &AppWindow, row: i32, value: i32) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let found: Option<(usize, ChatEntry)> = usize::try_from(row)
        .ok()
        .and_then(|row: usize| entries.row_data(row).map(|entry: ChatEntry| (row, entry)));
    if let Some((row, mut entry)) = found {
        entry.rating = if entry.rating == value { 0 } else { value };
        entries.set_row_data(row, entry);
    }
}
