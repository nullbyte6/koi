//! Finds the messages of the chat that hold what is searched, from the newest to the oldest,
//! without regard to case or accents.

use koi::calculation::unaccented;
use slint::{ComponentHandle, Model, ModelRc, Weak};

use crate::{AppWindow, ChatEntry, EntryKind, Find};

/// Answers the searches of the bar and its buttons.
pub fn connect(window: &AppWindow) {
    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Find>().on_search(move || {
        if let Some(window) = handle.upgrade() {
            show(&window, 0);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Find>().on_step(move |steps: i32| {
        if let Some(window) = handle.upgrade() {
            show(&window, steps);
            let find: Find<'_> = window.global::<Find>();
            find.set_visit(find.get_visit() % i32::MAX + 1);
        }
    });
}

/// Moves by `steps` matches from the current one, going round at both ends, or to the newest
/// match if the current message is no longer one.
fn show(window: &AppWindow, steps: i32) {
    let find: Find<'_> = window.global::<Find>();
    let rows: Vec<i32> = matching_rows(window, &find.get_query());
    let current: Option<usize> = rows.iter().position(|row: &i32| *row == find.get_row());
    let index: usize = current.map_or(0, |current: usize| {
        (current as i32 + steps).rem_euclid(rows.len() as i32) as usize
    });
    find.set_total(rows.len() as i32);
    find.set_position(rows.get(index).map_or(0, |_: &i32| index as i32 + 1));
    find.set_row(rows.get(index).copied().unwrap_or(-1));
}

/// The rows of the messages that hold the query, the newest first.
fn matching_rows(window: &AppWindow, query: &str) -> Vec<i32> {
    let wanted: String = plain(query);
    if wanted.trim().is_empty() {
        return Vec::new();
    }
    let entries: ModelRc<ChatEntry> = window.get_entries();
    (0..entries.row_count())
        .rev()
        .filter(|row: &usize| {
            entries.row_data(*row).is_some_and(|entry: ChatEntry| {
                matches!(
                    entry.kind,
                    EntryKind::User | EntryKind::Assistant | EntryKind::Reminder
                ) && plain(&entry.content).contains(&wanted)
            })
        })
        .map(|row: usize| row as i32)
        .collect()
}

/// The text in small letters and without accents.
fn plain(text: &str) -> String {
    text.to_lowercase().chars().map(unaccented).collect()
}
