//! The panel of Kura: its password vault inside Koi, which needs no model. Nothing of it
//! reaches the chat, the memories or the logs.

mod auto_lock;
mod clipboard;
mod danger;
mod entries;
mod gate;
mod hello_switch;
mod import;
mod session;

use slint::{ComponentHandle, Timer, Weak};

use crate::{AppWindow, Kura};

use self::session::Session;

/// Answers the panel for as long as the returned timer lives.
pub fn connect(window: &AppWindow) -> Option<Timer> {
    let session: Session = Session::new(koi::vault::default_path()?);
    gate::connect(window, &session);
    entries::connect(window, &session);
    import::connect(window, &session);
    hello_switch::connect(window, &session);
    danger::connect(window, &session);
    connect_panel(window, &session);
    Some(auto_lock::watch(window, &session))
}

/// Forgets what was copied, when Koi ends.
pub fn forget_copies() {
    clipboard::clear();
}

/// Brings the panel up and takes it down, which locks the vault.
fn connect_panel(window: &AppWindow, session: &Session) {
    let kura: Kura<'_> = window.global::<Kura>();

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    kura.on_show(move || {
        if let Some(window) = handle.upgrade() {
            session::show_gate(&window, &shared.path);
            window.global::<Kura>().set_open(true);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    kura.on_close(move || {
        if let Some(window) = handle.upgrade() {
            shared.close(&window);
        }
    });
}
