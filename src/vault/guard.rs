//! What the rest of Koi must know about the vault: whether its secrets could be read from the
//! screen or the clipboard, and who writes its file, which the Kura application shares.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::w;

/// Whether the panel of the vault is up.
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether the clipboard holds something copied from the vault.
static SECRET_COPIED: AtomicBool = AtomicBool::new(false);

/// Notes whether the panel of the vault is up.
pub fn set_panel_open(open: bool) {
    PANEL_OPEN.store(open, Ordering::Relaxed);
}

/// Notes whether the clipboard holds something copied from the vault.
pub fn set_secret_copied(copied: bool) {
    SECRET_COPIED.store(copied, Ordering::Relaxed);
}

/// Whether the model could read a secret of the vault from the screen or the clipboard.
pub fn is_exposed() -> bool {
    PANEL_OPEN.load(Ordering::Relaxed) || SECRET_COPIED.load(Ordering::Relaxed)
}

/// The place of the only writer, held until it is dropped. It takes the name that the Kura
/// application takes when it starts.
pub struct Claim {
    event: isize,
}

impl Claim {
    /// Takes the place, or `None` while the Kura application has it.
    pub fn take() -> Option<Self> {
        let event: HANDLE =
            unsafe { CreateEventW(None, false, false, w!("Local\\KuraShowWindow")) }.ok()?;
        let taken: bool = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let claim: Self = Self {
            event: event.0 as isize,
        };
        (!taken).then_some(claim)
    }
}

impl Drop for Claim {
    /// Frees the place.
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(HANDLE(self.event as *mut _)) };
    }
}
