//! Answers the lock screen of the panel.

use std::path::PathBuf;
use std::thread;

use koi::vault::hello::{self, HelloError};
use koi::vault::{Vault, VaultError};
use slint::{ComponentHandle, SharedString, Weak};
use zeroize::Zeroizing;

use super::session::Session;
use crate::{AppWindow, Kura, VaultNotice};

/// Creates or unlocks the vault with the typed password, away from the interface because
/// deriving the key takes a while.
pub fn connect(window: &AppWindow, session: &Session) {
    connect_hello(window, session);
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    window
        .global::<Kura>()
        .on_submit(move |password: SharedString, repeated: SharedString| {
            let Some(window) = handle.upgrade() else {
                return;
            };
            let creating: bool = window.global::<Kura>().get_creating();
            if creating && password != repeated {
                window.global::<Kura>().set_notice(VaultNotice::Mismatch);
                return;
            }
            let password: Zeroizing<String> = Zeroizing::new(password.to_string());
            let path: PathBuf = session.path.clone();
            open_away(&window, &session, move || {
                if creating {
                    let _ = hello::disable(&path);
                    Vault::create(path, &password)
                } else {
                    Vault::open(path, &password)
                }
                .map_err(|error: VaultError| notice_of(&error))
            });
        });
}

/// Unlocks with Windows Hello, which asks the user to confirm.
fn connect_hello(window: &AppWindow, session: &Session) {
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    window.global::<Kura>().on_hello_unlock(move || {
        let Some(window) = handle.upgrade() else {
            return;
        };
        let path: PathBuf = session.path.clone();
        open_away(&window, &session, move || {
            hello::unlock(path).map_err(|error: HelloError| hello_notice_of(&error))
        });
    });
}

/// What the panel says about a failure of Windows Hello.
pub fn hello_notice_of(error: &HelloError) -> VaultNotice {
    match error {
        HelloError::Refused => VaultNotice::HelloRefused,
        HelloError::Damaged => VaultNotice::HelloStale,
        HelloError::Windows(_) | HelloError::Disk(_) => VaultNotice::HelloFailed,
        HelloError::Vault(error) => notice_of(error),
    }
}

/// What the panel says about a failure of the vault.
pub fn notice_of(error: &VaultError) -> VaultNotice {
    match error {
        VaultError::AlreadyExists => VaultNotice::AlreadyExists,
        VaultError::ShortPassword => VaultNotice::ShortPassword,
        VaultError::NotAVault => VaultNotice::NotAVault,
        VaultError::UnknownVersion => VaultNotice::UnknownVersion,
        VaultError::WrongPassword => VaultNotice::WrongPassword,
        VaultError::Damaged => VaultNotice::Damaged,
        VaultError::Encryption | VaultError::Disk(_) => VaultNotice::Failed,
    }
}

/// Runs `open` on another thread and shows the vault it gives, or why it stays locked.
pub fn open_away(
    window: &AppWindow,
    session: &Session,
    open: impl FnOnce() -> Result<Vault, VaultNotice> + Send + 'static,
) {
    let kura: Kura<'_> = window.global::<Kura>();
    if !session.claim() {
        kura.set_notice(VaultNotice::InUse);
        return;
    }
    kura.set_busy(true);
    kura.set_notice(VaultNotice::None);
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    thread::spawn(move || {
        let result: Result<Vault, VaultNotice> = open();
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            window.global::<Kura>().set_busy(false);
            match result {
                Ok(vault) => session.unlock(&window, vault),
                Err(notice) => {
                    session.release();
                    window.global::<Kura>().set_notice(notice);
                }
            }
        });
    });
}
