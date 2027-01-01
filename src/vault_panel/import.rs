//! Lets the user pick a CSV of a browser and adds its passwords to the vault.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::pin::Pin;

use koi::vault::VaultError;
use koi::vault::csv_import::{self, ImportError};
use koi::vault::entry::Entry;
use rfd::{AsyncFileDialog, FileHandle};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{ComponentHandle, Weak};
use zeroize::Zeroizing;

use super::session::Session;
use super::{entries, gate};
use crate::{AppWindow, Kura, VaultNotice};

/// Largest file that is read.
const LARGEST_FILE: u64 = 10 * 1024 * 1024;

/// The dialog while the user chooses.
type PickedFile = Pin<Box<dyn Future<Output = Option<FileHandle>>>>;

/// Answers the import button.
pub fn connect(window: &AppWindow, session: &Session) {
    let handle: Weak<AppWindow> = window.as_weak();
    let session: Session = session.clone();
    window.global::<Kura>().on_import(move || {
        if let Some(window) = handle.upgrade() {
            choose(&window, session.clone());
        }
    });
}

/// Opens the dialog and imports the chosen file.
fn choose(window: &AppWindow, session: Session) {
    let dialog: Option<PickedFile> = window.window().with_winit_window(|parent: &WinitWindow| {
        Box::pin(
            AsyncFileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_parent(parent)
                .pick_file(),
        ) as PickedFile
    });
    let Some(dialog) = dialog else {
        return;
    };
    let handle: Weak<AppWindow> = window.as_weak();
    let _ = slint::spawn_local(async move {
        let picked: Option<FileHandle> = dialog.await;
        if let (Some(file), Some(window)) = (picked, handle.upgrade()) {
            let notice: VaultNotice = match import(&window, &session, file.path()) {
                Ok(()) => VaultNotice::Imported,
                Err(notice) => notice,
            };
            entries::refresh(&window, &session);
            window.global::<Kura>().set_notice(notice);
        }
    });
}

/// Adds the entries of the file that the vault does not have and shows how many they were.
fn import(window: &AppWindow, session: &Session, file: &Path) -> Result<(), VaultNotice> {
    let mut content: Zeroizing<Vec<u8>> = Zeroizing::new(Vec::new());
    fs::File::open(file)
        .and_then(|file: fs::File| file.take(LARGEST_FILE + 1).read_to_end(&mut content))
        .map_err(|_: std::io::Error| VaultNotice::UnreadableFile)?;
    if content.len() as u64 > LARGEST_FILE {
        return Err(VaultNotice::UnreadableFile);
    }
    let found: Vec<Entry> =
        csv_import::parse(&content).map_err(|error: ImportError| match error {
            ImportError::NoPasswordColumn => VaultNotice::NoPasswordColumn,
            ImportError::Unreadable => VaultNotice::UnreadableFile,
        })?;
    let mut guard = session.vault();
    let vault = guard.as_mut().ok_or(VaultNotice::None)?;
    let added: usize = vault
        .add_all(found)
        .map_err(|error: VaultError| gate::notice_of(&error))?;
    window.global::<Kura>().set_imported(added as i32);
    Ok(())
}
