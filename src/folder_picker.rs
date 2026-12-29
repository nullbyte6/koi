//! Choice of another working folder from the pill that names it. Koi starts again there,
//! as it does when it is opened in another folder.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Command;

use rfd::{AsyncFileDialog, FileHandle};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Weak};

use crate::AppWindow;

/// The dialog while the user chooses.
type PickedFolder = Pin<Box<dyn Future<Output = Option<FileHandle>>>>;

/// Asks for a folder when the pill of the folder is pressed.
pub fn connect(window: &AppWindow, workspace: PathBuf) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_choose_folder(move || {
        if let Some(window) = window_handle.upgrade() {
            choose(&window, workspace.clone());
        }
    });
}

/// Opens the dialog, starting in the working folder.
fn choose(window: &AppWindow, workspace: PathBuf) {
    let dialog: Option<PickedFolder> =
        window
            .window()
            .with_winit_window(|parent: &slint::winit_030::winit::window::Window| {
                Box::pin(
                    AsyncFileDialog::new()
                        .set_directory(&workspace)
                        .set_parent(parent)
                        .pick_folder(),
                ) as PickedFolder
            });
    let Some(dialog) = dialog else {
        return;
    };
    let window_handle: Weak<AppWindow> = window.as_weak();
    let spawned: Result<slint::JoinHandle<()>, slint::EventLoopError> =
        slint::spawn_local(async move {
            let picked: Option<FileHandle> = dialog.await;
            if let (Some(folder), Some(window)) = (picked, window_handle.upgrade())
                && folder.path() != workspace
                && let Err(error) = start_in(folder.path())
            {
                window.set_error_text(format!("Could not change the folder: {error}").into());
            }
        });
    if let Err(error) = spawned {
        window.set_error_text(format!("Could not open the folder dialog: {error}").into());
    }
}

/// Starts a Koi in the folder, for which this one makes way.
fn start_in(folder: &Path) -> std::io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg(folder)
        .spawn()
        .map(|_: std::process::Child| ())
}
