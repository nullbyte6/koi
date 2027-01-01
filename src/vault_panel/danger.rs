//! Answers the screen of the panel that deletes data.

use koi::vault::hello::{self, HelloError};
use koi::vault::{self, VaultError};
use slint::{ComponentHandle, SharedString, Weak};

use super::session::Session;
use super::{clipboard, entries, gate};
use crate::{AppWindow, Kura, VaultNotice};

/// Text that has to be typed before anything is deleted.
const CONFIRMATION: &str = "DELETE";

/// Answers the two deletions.
pub fn connect(window: &AppWindow, session: &Session) {
    let kura: Kura<'_> = window.global::<Kura>();

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    kura.on_delete_entries(move || {
        if let Some(window) = handle.upgrade()
            && take_confirmation(&window)
        {
            delete_entries(&window, &shared);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    kura.on_delete_vault(move || {
        if let Some(window) = handle.upgrade()
            && take_confirmation(&window)
        {
            delete_vault(&window, &shared);
        }
    });
}

/// Whether the confirmation is typed, which is then emptied.
fn take_confirmation(window: &AppWindow) -> bool {
    let kura: Kura<'_> = window.global::<Kura>();
    let confirmed: bool = kura.get_confirmation() == CONFIRMATION;
    kura.set_confirmation(SharedString::default());
    confirmed
}

/// Empties the vault and removes its backup, which still holds the passwords.
fn delete_entries(window: &AppWindow, session: &Session) {
    let result: Result<(), VaultError> = match session.vault().as_mut() {
        Some(vault) => vault.delete_entries(),
        None => return,
    };
    clipboard::clear();
    entries::refresh(window, session);
    let notice: VaultNotice = match result {
        Ok(()) => VaultNotice::EntriesDeleted,
        Err(error) => gate::notice_of(&error),
    };
    window.global::<Kura>().set_notice(notice);
}

/// Removes the vault and returns to the screen that creates one.
fn delete_vault(window: &AppWindow, session: &Session) {
    if session.vault().as_ref().is_none() {
        return;
    }
    let result: Result<(), VaultNotice> = hello::disable(&session.path)
        .map_err(|error: HelloError| gate::hello_notice_of(&error))
        .and_then(|()| {
            vault::delete(&session.path).map_err(|error: VaultError| gate::notice_of(&error))
        });
    match result {
        Ok(()) => {
            session.lock(window);
            window
                .global::<Kura>()
                .set_notice(VaultNotice::VaultDeleted);
        }
        Err(notice) => window.global::<Kura>().set_notice(notice),
    }
}
