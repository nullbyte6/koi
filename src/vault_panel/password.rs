//! Changes the master password from the settings of the panel.

use std::thread;

use koi::vault::VaultError;
use koi::vault::hello;
use slint::{ComponentHandle, SharedString, Weak};
use zeroize::Zeroizing;

use super::gate;
use super::session::Session;
use crate::{AppWindow, Kura, VaultNotice};

/// Answers the change of password, away from the interface because deriving the keys takes
/// a while.
pub fn connect(window: &AppWindow, session: &Session) {
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    window.global::<Kura>().on_change_password(
        move |current: SharedString, new: SharedString, repeated: SharedString| {
            let Some(window) = handle.upgrade() else {
                return;
            };
            let kura: Kura<'_> = window.global::<Kura>();
            if new != repeated {
                kura.set_notice(VaultNotice::Mismatch);
                return;
            }
            let current: Zeroizing<String> = Zeroizing::new(current.to_string());
            let new: Zeroizing<String> = Zeroizing::new(new.to_string());
            kura.set_busy(true);
            kura.set_notice(VaultNotice::None);
            change(handle.clone(), session.clone(), current, new);
        },
    );
}

/// Changes the password on another thread. Windows Hello unlocks with what the change
/// replaces, so it is turned off.
fn change(
    handle: Weak<AppWindow>,
    session: Session,
    current: Zeroizing<String>,
    new: Zeroizing<String>,
) {
    thread::spawn(move || {
        let result: Result<(), VaultError> = match session.vault().as_mut() {
            Some(vault) => vault.change_password(&current, &new),
            None => Ok(()),
        };
        let had_hello: bool = hello::is_enabled(&session.path);
        let notice: VaultNotice = match result {
            Err(error) => gate::notice_of(&error),
            Ok(()) if !had_hello => VaultNotice::PasswordChanged,
            Ok(()) => match hello::disable(&session.path) {
                Ok(()) => VaultNotice::PasswordChangedHelloOff,
                Err(error) => gate::hello_notice_of(&error),
            },
        };
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            let kura: Kura<'_> = window.global::<Kura>();
            kura.set_busy(false);
            kura.set_hello_enabled(hello::is_enabled(&session.path));
            kura.set_notice(notice);
        });
    });
}
