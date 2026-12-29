//! Reads a reply aloud when the user asks for it, which is the only time Koi speaks it.

use std::cell::Cell;

use koi::math;
use koi::speech::{Sentences, Speaker};
use slint::{ComponentHandle, Model, Weak};

use crate::{AppWindow, ChatEntry};

/// Reads a reply when the user presses the button below it. Pressing it again while it
/// sounds silences it.
pub fn connect(window: &AppWindow, speaker: Speaker) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let reading: Cell<Option<usize>> = Cell::new(None);
    window.on_read_aloud(move |row: i32| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let repeated: bool = speaker.is_playing() && reading.get() == Some(row);
        speaker.stop();
        if repeated {
            return;
        }
        if let Some(entry) = window.get_entries().row_data(row) {
            reading.set(Some(row));
            read(&speaker, &entry);
        }
    });
}

/// Queues the sentences of a message, leaving out its blocks of code.
fn read(speaker: &Speaker, entry: &ChatEntry) {
    let mut sentences: Sentences = Sentences::default();
    let mut ready: Vec<String> = sentences.push(&math::readable(&entry.content));
    ready.extend(sentences.flush());
    for sentence in ready {
        speaker.say(sentence);
    }
}
