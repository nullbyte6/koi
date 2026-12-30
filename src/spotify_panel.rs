//! Connects the Spotify account from the settings and shows whether it is connected.

use std::cell::RefCell;
use std::rc::Rc;

use koi::launch;
use koi::spotify;
use slint::{ComponentHandle, SharedString, Weak};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::{AppWindow, Preferences};

/// The sign in in progress, if there is one.
type SignIn = Rc<RefCell<Option<JoinHandle<()>>>>;

/// Shows the state of the account and reacts to the buttons that connect and forget it.
pub fn connect(window: &AppWindow, runtime: Handle) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.set_spotify_redirect(spotify::REDIRECT_URI.into());
    preferences.set_spotify_connected(spotify::is_connected());
    let sign_in: SignIn = SignIn::default();

    let handle: Weak<AppWindow> = window.as_weak();
    let pending: SignIn = sign_in.clone();
    preferences.on_connect_spotify(move |client_id: SharedString| {
        stop(&pending);
        if let Some(window) = handle.upgrade() {
            let task: JoinHandle<()> = start(&window, &runtime, client_id.to_string());
            *pending.borrow_mut() = Some(task);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    preferences.on_disconnect_spotify(move || {
        stop(&sign_in);
        if let Some(window) = handle.upgrade() {
            disconnect(&window);
        }
    });
}

/// Forgets the account and shows it.
pub fn disconnect(window: &AppWindow) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    let error: String = spotify::disconnect().err().unwrap_or_default();
    preferences.set_spotify_connecting(false);
    preferences.set_spotify_connected(spotify::is_connected());
    preferences.set_spotify_error(error.into());
}

/// Gives up the sign in in progress.
fn stop(sign_in: &SignIn) {
    if let Some(task) = sign_in.borrow_mut().take() {
        task.abort();
    }
}

/// Signs in on the browser in the background and shows how it went.
fn start(window: &AppWindow, runtime: &Handle, client_id: String) -> JoinHandle<()> {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.set_spotify_connecting(true);
    preferences.set_spotify_error(SharedString::default());
    let handle: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        let result: Result<(), String> = spotify::connect(&client_id, launch::open_web_page).await;
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            let preferences: Preferences<'_> = window.global::<Preferences>();
            preferences.set_spotify_connecting(false);
            preferences.set_spotify_connected(spotify::is_connected());
            preferences.set_spotify_error(result.err().unwrap_or_default().into());
        });
    })
}
