//! Copies that Windows keeps out of its history and that do not stay in the clipboard.

use std::cell::RefCell;
use std::time::Duration;

use arboard::{Clipboard, SetExtWindows};
use koi::vault::guard;
use slint::{Timer, TimerMode};
use zeroize::Zeroizing;

/// Time that a copy stays in the clipboard.
pub const LIFETIME: Duration = Duration::from_secs(30);

thread_local! {
    static COPIED: RefCell<Option<Zeroizing<String>>> = const { RefCell::new(None) };
    static EXPIRY: Timer = Timer::default();
}

/// Puts the text in the clipboard, out of its history and of the synchronization between
/// devices, and takes it away after a while.
pub fn copy(text: &str) -> Result<(), arboard::Error> {
    Clipboard::new()?
        .set()
        .exclude_from_monitoring()
        .exclude_from_history()
        .exclude_from_cloud()
        .text(text)?;
    guard::set_secret_copied(true);
    COPIED.with(|copied: &RefCell<Option<Zeroizing<String>>>| {
        copied.replace(Some(Zeroizing::new(text.to_string())));
    });
    EXPIRY.with(|timer: &Timer| timer.start(TimerMode::SingleShot, LIFETIME, clear));
    Ok(())
}

/// Empties the clipboard if it still holds the last copy of Kura.
pub fn clear() {
    let Some(copied) = COPIED.with(|copied: &RefCell<Option<Zeroizing<String>>>| copied.take())
    else {
        return;
    };
    guard::set_secret_copied(false);
    if let Ok(mut clipboard) = Clipboard::new() {
        let holds_it: bool = clipboard
            .get_text()
            .is_ok_and(|text: String| *Zeroizing::new(text) == *copied);
        if holds_it {
            let _ = clipboard.clear();
        }
    }
}
