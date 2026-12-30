//! The fun fact that greets an empty chat, taken from those of Koi and those that the user
//! writes in `facts.txt`, one per line.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::{ComponentHandle, Model, SharedString, Weak};

use crate::AppWindow;

/// Puts a fact picked by chance on the window.
fn show_another(window: &AppWindow, file: &PathBuf) {
    let own: String = fs::read_to_string(file).unwrap_or_default();
    let facts: Vec<SharedString> = window
        .get_fun_facts()
        .iter()
        .chain(
            own.lines()
                .map(str::trim)
                .filter(|line: &&str| !line.is_empty())
                .map(SharedString::from),
        )
        .collect();
    let chance: usize = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time: std::time::Duration| {
            time.subsec_nanos() as usize / 100
        });
    if !facts.is_empty() {
        window.set_fun_fact(facts[chance % facts.len()].clone());
    }
}

/// Shows a fact now and another every time the window asks for one.
pub fn connect(window: &AppWindow, file: PathBuf) {
    show_another(window, &file);
    let handle: Weak<AppWindow> = window.as_weak();
    window.on_next_fun_fact(move || {
        if let Some(window) = handle.upgrade() {
            show_another(&window, &file);
        }
    });
}
