//! Connects the attach button and the attachment pills to the files of the next message.

use std::num::TryFromIntError;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::MutexGuard;

use arboard::{Clipboard, ImageData};
use image::{DynamicImage, RgbaImage};
use koi::attachments::{Attachment, Content, MAX_ATTACHMENTS};
use koi::capture;
use rfd::{AsyncFileDialog, FileHandle};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel, Weak};

use crate::{AppWindow, AttachedItem, Conversing, Session, lock, thumbnail};

/// Answer of the file dialog, which arrives when the user closes it.
type PickedFiles = Pin<Box<dyn Future<Output = Option<Vec<FileHandle>>>>>;

/// Shows the files that go with the next message, with a preview of the pictures.
pub fn show(window: &AppWindow, attachments: &[Attachment]) {
    let items: Vec<AttachedItem> = attachments
        .iter()
        .map(|attachment: &Attachment| AttachedItem {
            name: attachment.name.as_str().into(),
            preview: preview(attachment).unwrap_or_default(),
        })
        .collect();
    window.set_attachments(ModelRc::new(VecModel::from(items)));
}

/// The thumbnail of an attachment, if it is a picture.
pub fn preview(attachment: &Attachment) -> Option<Image> {
    match &attachment.content {
        Content::Picture(picture) => thumbnail::of(picture),
        Content::Text(_) => None,
    }
}

/// Name given to a picture pasted from the clipboard, which has none.
const PASTED_PICTURE: &str = "clipboard.png";

/// Opens the file dialog from the attach button, takes the files dropped or pasted and
/// removes the pills that are pressed.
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
    let shared: Conversing = conversing.clone();
    window.on_drop_file(move |path: SharedString| {
        if let Some(window) = window_handle.upgrade() {
            add(&window, &shared, vec![PathBuf::from(path.as_str())]);
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let shared: Conversing = conversing.clone();
    window.on_paste_attachment(move || {
        window_handle
            .upgrade()
            .is_some_and(|window: AppWindow| paste(&window, &shared))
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
                window.set_error_text(SharedString::new());
                let paths: Vec<PathBuf> = files
                    .iter()
                    .map(|file: &FileHandle| file.path().to_path_buf())
                    .collect();
                add(&window, &conversing, paths);
            }
        });
    if let Err(error) = spawned {
        window.set_error_text(format!("Could not open the file dialog: {error}").into());
    }
}

/// Attaches the files or the picture in the clipboard. Returns false when it holds neither,
/// so that the field pastes its text.
fn paste(window: &AppWindow, conversing: &Conversing) -> bool {
    let Ok(mut clipboard) = Clipboard::new() else {
        return false;
    };
    if let Ok(files) = clipboard.get().file_list()
        && !files.is_empty()
    {
        window.set_error_text(SharedString::new());
        add(window, conversing, files);
        return true;
    }
    if clipboard
        .get_text()
        .is_ok_and(|text: String| !text.is_empty())
    {
        return false;
    }
    let Ok(picture) = clipboard.get_image() else {
        return false;
    };
    window.set_error_text(SharedString::new());
    match pasted(picture) {
        Ok(attachment) => push(window, conversing, attachment),
        Err(message) => window.set_error_text(message.into()),
    }
    true
}

/// The attachment of a picture copied without a file.
pub fn pasted(picture: ImageData<'_>) -> Result<Attachment, String> {
    let width: u32 =
        u32::try_from(picture.width).map_err(|error: TryFromIntError| error.to_string())?;
    let height: u32 =
        u32::try_from(picture.height).map_err(|error: TryFromIntError| error.to_string())?;
    let pixels: RgbaImage = RgbaImage::from_raw(width, height, picture.bytes.into_owned())
        .ok_or("the picture of the clipboard is incomplete")?;
    Ok(Attachment {
        name: PASTED_PICTURE.to_string(),
        path: PASTED_PICTURE.to_string(),
        content: Content::Picture(capture::encode(DynamicImage::ImageRgba8(pixels))?),
    })
}

/// Adds one attachment if it still fits in the message.
fn push(window: &AppWindow, conversing: &Conversing, attachment: Attachment) {
    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    if state.attachments.len() < MAX_ATTACHMENTS {
        state.attachments.push(attachment);
    } else {
        window.set_error_text(too_many());
    }
    show(window, &state.attachments);
}

/// Says that the message holds no more files.
fn too_many() -> SharedString {
    format!("No more than {MAX_ATTACHMENTS} files fit in a message").into()
}

/// Reads the files and reports the ones that cannot be attached.
fn add(window: &AppWindow, conversing: &Conversing, files: Vec<PathBuf>) {
    let mut state: MutexGuard<'_, Session> = lock(&conversing.session);
    for file in files {
        if state.attachments.len() >= MAX_ATTACHMENTS {
            window.set_error_text(too_many());
            break;
        }
        match Attachment::load(&file) {
            Ok(attachment) => state.attachments.push(attachment),
            Err(message) => window.set_error_text(message.into()),
        }
    }
    show(window, &state.attachments);
}
