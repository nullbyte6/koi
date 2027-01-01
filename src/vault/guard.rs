//! What the rest of Koi must know about the vault: whether its secrets could be read from the
//! screen or the clipboard.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the panel of the vault is up.
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether the clipboard holds something copied from the vault.
static SECRET_COPIED: AtomicBool = AtomicBool::new(false);

/// Whether a card of the chat shows accounts of the vault.
static CARD_OPEN: AtomicBool = AtomicBool::new(false);

/// Notes whether the panel of the vault is up.
pub fn set_panel_open(open: bool) {
    PANEL_OPEN.store(open, Ordering::Relaxed);
}

/// Notes whether a card of the chat shows accounts of the vault.
pub fn set_card_open(open: bool) {
    CARD_OPEN.store(open, Ordering::Relaxed);
}

/// Notes whether the clipboard holds something copied from the vault.
pub fn set_secret_copied(copied: bool) {
    SECRET_COPIED.store(copied, Ordering::Relaxed);
}

/// Whether the model could read a secret of the vault from the screen or the clipboard.
pub fn is_exposed() -> bool {
    PANEL_OPEN.load(Ordering::Relaxed)
        || CARD_OPEN.load(Ordering::Relaxed)
        || SECRET_COPIED.load(Ordering::Relaxed)
}
