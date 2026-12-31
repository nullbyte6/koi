//! Connects the `@` mentions of the prompt box with the files of the working folder.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use koi::attachments::{Attachment, MAX_ATTACHMENTS};
use koi::mentions;
use slint::{Color, ComponentHandle, ModelRc, SharedString, StyledText, VecModel};

use crate::{AppWindow, Mentions, Theme};

/// What is known of the text of the prompt box.
#[derive(Default)]
struct Typing {
    text: String,
    cursor: usize,
    files: Vec<String>,
}

/// Suggests files while a mention is typed and colors the mentions of existing files.
pub fn connect(window: &AppWindow, workspace: &Path) {
    let global: Mentions<'_> = window.global::<Mentions>();
    let folder: PathBuf = workspace.to_path_buf();
    let typing: Rc<RefCell<Typing>> = Rc::default();
    let window_handle: slint::Weak<AppWindow> = window.as_weak();
    let searched: Rc<RefCell<Typing>> = typing.clone();
    global.on_search(move |text: SharedString| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let mut typing: std::cell::RefMut<'_, Typing> = searched.borrow_mut();
        typing.cursor = mentions::edit_end(&typing.text, &text);
        typing.text = text.to_string();
        show(&window, &mut typing, &folder);
    });
    let window_handle: slint::Weak<AppWindow> = window.as_weak();
    global.on_complete(move |file: SharedString| {
        let typing: std::cell::Ref<'_, Typing> = typing.borrow();
        let (text, cursor): (String, usize) =
            mentions::complete(&typing.text, typing.cursor, &file);
        if let Some(window) = window_handle.upgrade() {
            window.global::<Mentions>().set_cursor(cursor as i32);
        }
        text.into()
    });
}

/// Shows the suggestions and the colored mentions of the text. The folder is listed when
/// a mention starts.
fn show(window: &AppWindow, typing: &mut Typing, folder: &Path) {
    let query: Option<&str> = mentions::typed(&typing.text[..typing.cursor]);
    let has_mention: bool = typing.text.contains('@');
    if has_mention && (query == Some("") || typing.files.is_empty()) {
        typing.files = mentions::files(folder);
    }
    let matches: Vec<SharedString> = query.map_or_else(Vec::new, |query: &str| {
        mentions::suggestions(&typing.files, query)
            .into_iter()
            .map(SharedString::from)
            .collect()
    });
    let accent: Color = window.global::<Theme>().get_accent().color();
    let color: String = format!(
        "#{:02x}{:02x}{:02x}",
        accent.red(),
        accent.green(),
        accent.blue()
    );
    let lines: Vec<StyledText> = if has_mention {
        typing
            .text
            .split('\n')
            .map(|line: &str| {
                StyledText::from_markdown(&mentions::marked(line, &typing.files, &color))
                    .unwrap_or_default()
            })
            .collect()
    } else {
        Vec::new()
    };
    let global: Mentions<'_> = window.global::<Mentions>();
    global.set_matches(ModelRc::new(VecModel::from(matches)));
    global.set_highlighted(ModelRc::new(VecModel::from(lines)));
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
