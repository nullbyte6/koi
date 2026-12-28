//! Connects the attach button and the attachment pills to the files of the next message.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::MutexGuard;

use koi::attachments::{Attachment, MAX_ATTACHMENTS};
use rfd::{AsyncFileDialog, FileHandle};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::{AppWindow, Conversing, Session, lock};

/// Answer of the file dialog, which arrives when the user closes it.
type PickedFiles = Pin<Box<dyn Future<Output = Option<Vec<FileHandle>>>>>;

/// Shows the names of the files that go with the next message.
pub fn show(window: &AppWindow, attachments: &[Attachment]) {
    let names: Vec<SharedString> = attachments
        .iter()
        .map(|attachment: &Attachment| attachment.name.as_str().into())
        .collect();
    window.set_attachments(ModelRc::new(VecModel::from(names)));
}

/// Opens the file dialog from the attach button and removes the pills that are pressed.
pub fn connect(window: &AppWindow, conversing: Conversing, folder: PathBuf) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let shared: Conversing = conversing.clone();
    window.on_attach(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        choose(&window, shared.clone(), folder.clone());
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    window.on_remove_attachment(move |index: i32| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
        if let Ok(index) = usize::try_from(index)
            && index < state.attachments.len()
        {
            state.attachments.remove(index);
        }
        show(&window, &state.attachments);
    });
}

/// Asks for files, starting in the working folder, and adds those the user picks.
fn choose(window: &AppWindow, conversing: Conversing, folder: PathBuf) {
    let dialog: Option<PickedFiles> =
        window
            .window()
            .with_winit_window(|parent: &slint::winit_030::winit::window::Window| {
                Box::pin(
                    AsyncFileDialog::new()
                        .set_directory(&folder)
                        .set_parent(parent)
                        .pick_files(),
                ) as PickedFiles
            });
    let Some(dialog) = dialog else {
        return;
    };
    let window_handle: Weak<AppWindow> = window.as_weak();
    let spawned: Result<slint::JoinHandle<()>, slint::EventLoopError> =
        slint::spawn_local(async move {
            let picked: Option<Vec<FileHandle>> = dialog.await;
            if let (Some(files), Some(window)) = (picked, window_handle.upgrade()) {
                add(&window, &conversing, files);
            }
        });
    if let Err(error) = spawned {
        window.set_error_text(format!("Could not open the file dialog: {error}").into());
    }
}

/// Reads the picked files and reports the ones that cannot be attached.
fn add(window: &AppWindow, conversing: &Conversing, files: Vec<FileHandle>) {
    window.set_error_text(SharedString::new());
    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    for file in files {
        if state.attachments.len() >= MAX_ATTACHMENTS {
            window.set_error_text(
                format!("No more than {MAX_ATTACHMENTS} files fit in a message").into(),
            );
            break;
        }
        match Attachment::load(file.path()) {
            Ok(attachment) => state.attachments.push(attachment),
            Err(message) => window.set_error_text(message.into()),
        }
    }
    show(window, &state.attachments);
}
