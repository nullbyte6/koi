//! Connects the `@` mentions of the prompt box with the files of the working folder.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use koi::attachments::{Attachment, MAX_ATTACHMENTS};
use koi::mentions;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{AppWindow, Mentions};

/// Suggests files while a mention is typed. The folder is listed when a mention starts.
pub fn connect(window: &AppWindow, workspace: &Path) {
    let global: Mentions<'_> = window.global::<Mentions>();
    let window_handle: slint::Weak<AppWindow> = window.as_weak();
    let folder: PathBuf = workspace.to_path_buf();
    let listed: RefCell<Vec<String>> = RefCell::new(Vec::new());
    global.on_search(move |text: SharedString| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let matches: Vec<SharedString> = match mentions::typed(&text) {
            Some(query) => {
                let mut files: std::cell::RefMut<'_, Vec<String>> = listed.borrow_mut();
                if query.is_empty() || files.is_empty() {
                    *files = mentions::files(&folder);
                }
                mentions::suggestions(&files, query)
                    .into_iter()
                    .map(SharedString::from)
                    .collect()
            }
            None => Vec::new(),
        };
        window
            .global::<Mentions>()
            .set_matches(ModelRc::new(VecModel::from(matches)));
    });
    global.on_complete(|text: SharedString, file: SharedString| {
        mentions::complete(&text, &file).into()
    });
}

/// Adds the files that the message mentions to those already attached, as far as they fit.
/// A mentioned file that cannot be read is left out.
pub fn attach(message: &str, workspace: &Path, attached: &mut Vec<Attachment>) {
    for path in mentions::mentioned(message, workspace) {
        let shown: String = path.display().to_string();
        let repeated: bool = attached
            .iter()
            .any(|attachment: &Attachment| attachment.path == shown);
        if attached.len() < MAX_ATTACHMENTS
            && !repeated
            && let Ok(attachment) = Attachment::load(&path)
        {
            attached.push(attachment);
        }
    }
}
