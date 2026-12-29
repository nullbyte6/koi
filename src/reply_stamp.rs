//! When each reply ended and how long it took.

use std::time::Instant;

use slint::{Model, ModelRc};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::{AppWindow, ChatEntry, EntryKind};

/// Writes on the newest reply of the turn that began at `started` the time it ended and
/// how long it took.
pub fn stamp(window: &AppWindow, started: Instant) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    let Some(row) = latest_reply_row(&entries) else {
        return;
    };
    if let Some(mut entry) = entries.row_data(row) {
        entry.time = clock_time().into();
        entry.elapsed = duration(started.elapsed().as_secs()).into();
        entries.set_row_data(row, entry);
    }
}

/// Row of the newest reply written after the latest message of the user.
fn latest_reply_row(entries: &ModelRc<ChatEntry>) -> Option<usize> {
    for row in (0..entries.row_count()).rev() {
        match entries.row_data(row)?.kind {
            EntryKind::Assistant => return Some(row),
            EntryKind::User | EntryKind::Voice => return None,
            _ => {}
        }
    }
    None
}

/// The local time of the computer, as hours and minutes.
fn clock_time() -> String {
    let now: windows::Win32::Foundation::SYSTEMTIME = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", now.wHour, now.wMinute)
}

/// A number of seconds in the units a person would use.
fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        _ => format!("{} min {} s", seconds / 60, seconds % 60),
    }
}
