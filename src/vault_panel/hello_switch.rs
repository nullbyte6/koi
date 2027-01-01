//! Turns Windows Hello on and off from the panel.

use std::thread;

use koi::vault::hello::{self, Enrollment, HelloError};
use slint::{ComponentHandle, Weak};

use super::gate;
use super::session::Session;
use crate::{AppWindow, Kura, VaultNotice};

/// Shows the button if the computer has Windows Hello and answers it.
pub fn connect(window: &AppWindow, session: &Session) {
    look_for_hello(window);
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    window.global::<Kura>().on_toggle_hello(move || {
        let Some(window) = handle.upgrade() else {
            return;
        };
        if window.global::<Kura>().get_hello_enabled() {
            turn_off(&window, &session);
        } else {
            turn_on(&window, &session);
        }
    });
}

/// Asks Windows, away from the interface, whether it has Windows Hello.
fn look_for_hello(window: &AppWindow) {
    let handle: Weak<AppWindow> = window.as_weak();
    thread::spawn(move || {
        let supported: bool = hello::is_supported();
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            window.global::<Kura>().set_hello_supported(supported);
        });
    });
}

/// Forgets the key of Windows Hello.
fn turn_off(window: &AppWindow, session: &Session) {
    match hello::disable(&session.path) {
        Ok(()) => {
            window.global::<Kura>().set_hello_enabled(false);
            window.global::<Kura>().set_notice(VaultNotice::HelloOff);
        }
        Err(error) => window
            .global::<Kura>()
            .set_notice(gate::hello_notice_of(&error)),
    }
}

/// Asks the user to confirm with Windows Hello and lets it open the vault from then on.
fn turn_on(window: &AppWindow, session: &Session) {
    window.global::<Kura>().set_hello_busy(true);
    window.global::<Kura>().set_notice(VaultNotice::None);
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    thread::spawn(move || {
        let enrollment: Result<Enrollment, HelloError> = hello::enroll();
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            window.global::<Kura>().set_hello_busy(false);
            finish(&window, &session, enrollment);
        });
    });
}

/// Saves the enrollment, unless the vault was locked while Windows Hello waited.
fn finish(window: &AppWindow, session: &Session, enrollment: Result<Enrollment, HelloError>) {
    let saved: Result<(), HelloError> = match (enrollment, session.vault().as_ref()) {
        (Ok(enrollment), Some(vault)) => hello::save(&session.path, &enrollment, vault),
        (Ok(_), None) => return,
        (Err(error), _) => Err(error),
    };
    match saved {
        Ok(()) => {
            window.global::<Kura>().set_hello_enabled(true);
            window.global::<Kura>().set_notice(VaultNotice::HelloOn);
        }
        Err(error) => window
            .global::<Kura>()
            .set_notice(gate::hello_notice_of(&error)),
    }
}
