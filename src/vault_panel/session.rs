//! The unlocked vault, shared by what answers the panel, and how it is locked.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use koi::vault::Vault;
use koi::vault::guard::Claim;
use koi::vault::hello;
use slint::ComponentHandle;

use super::{clipboard, entries};
use crate::{AppWindow, Kura, VaultNotice};

/// Where the vault is, its content while it is unlocked and the hold on its file.
#[derive(Clone)]
pub struct Session {
    pub path: PathBuf,
    vault: Arc<Mutex<Option<Vault>>>,
    claim: Arc<Mutex<Option<Claim>>>,
}

impl Session {
    /// A locked session of the vault at `path`.
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            vault: Arc::default(),
            claim: Arc::default(),
        }
    }

    /// The vault, which is `None` while it is locked.
    pub fn vault(&self) -> MutexGuard<'_, Option<Vault>> {
        self.vault.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the vault file for Koi, unless the Kura application has it.
    pub fn claim(&self) -> bool {
        let mut claim: MutexGuard<'_, Option<Claim>> =
            self.claim.lock().unwrap_or_else(PoisonError::into_inner);
        if claim.is_none() {
            *claim = Claim::take();
        }
        claim.is_some()
    }

    /// Keeps the unlocked vault and shows its entries, unless the panel was closed meanwhile.
    pub fn unlock(&self, window: &AppWindow, vault: Vault) {
        if !window.global::<Kura>().get_open() {
            self.release();
            return;
        }
        *self.vault() = Some(vault);
        entries::clear(window);
        entries::refresh(window, self);
        window
            .global::<Kura>()
            .set_hello_enabled(hello::is_enabled(&self.path));
        window.global::<Kura>().set_unlocked(true);
    }

    /// Forgets the vault and everything of it that the window holds.
    pub fn lock(&self, window: &AppWindow) {
        *self.vault() = None;
        self.release();
        clipboard::clear();
        entries::clear(window);
        window.global::<Kura>().set_unlocked(false);
        show_gate(window, &self.path);
    }

    /// Locks and takes the panel down.
    pub fn close(&self, window: &AppWindow) {
        self.lock(window);
        window.global::<Kura>().set_open(false);
        super::set_exposed(window, false);
        window.invoke_focus_prompt();
    }

    /// Lets the Kura application use the file again.
    pub fn release(&self) {
        *self.claim.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Prepares the lock screen, to create a vault or to unlock the one there is.
pub fn show_gate(window: &AppWindow, path: &Path) {
    let kura: Kura<'_> = window.global::<Kura>();
    kura.set_creating(!path.exists());
    kura.set_hello(hello::is_enabled(path));
    kura.set_notice(VaultNotice::None);
}
