//! Brings the text selected in any application, or a part of the screen, to the mini window
//! to ask about it, and puts a reply back in place of the selection.

use std::cell::Cell;
use std::ffi::c_void;
use std::process::Command;
use std::rc::Rc;
use std::sync::MutexGuard;
use std::thread;
use std::time::{Duration, Instant};

use arboard::{Clipboard, ImageData};
use koi::attachments::{Attachment, Content, MAX_ATTACHMENTS};
use koi::settings::language_at;
use koi::translation::translate;
use slint::{ComponentHandle, Weak};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_C, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use crate::{AppWindow, Conversing, Preferences, Session, VoiceMode, attach, lock, show_options};

/// Name of the attachment with the selected text.
pub const SELECTION_NAME: &str = "Selected text";

/// Name of the attachment with the part of the screen.
const CLIP_NAME: &str = "Screen clip.png";

/// Address that opens the tool of Windows to cut out a part of the screen.
const SNIPPING_ADDRESS: &str = "ms-screenclip:";

/// What the user is offered to ask about what was brought.
const QUESTIONS: [&str; 4] = [
    "Fix the spelling and grammar",
    "Explain this",
    "Summarize this",
    "Translate this into my language",
];

/// Longest wait for the user to let go of the keys of the shortcut.
const RELEASE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Longest wait for an application to copy its selection.
const COPY_TIMEOUT: Duration = Duration::from_millis(800);

/// Longest wait for the user to cut out a part of the screen.
const SNIP_TIMEOUT: Duration = Duration::from_secs(60);

/// Pause between checks of the keys and of the clipboard.
const POLL_INTERVAL: Duration = Duration::from_millis(30);

/// Time given to an application to take the focus or to read what is pasted in it.
const SETTLE_TIME: Duration = Duration::from_millis(300);

/// What the clipboard held before Koi used it. Only text and pictures are kept.
enum Saved {
    Text(String),
    Picture(ImageData<'static>),
    Nothing,
}

impl Saved {
    /// Keeps what the clipboard holds now.
    fn of(clipboard: &mut Clipboard) -> Self {
        if let Ok(text) = clipboard.get_text() {
            Self::Text(text)
        } else if let Ok(picture) = clipboard.get_image() {
            Self::Picture(picture)
        } else {
            Self::Nothing
        }
    }

    /// Puts it back in the clipboard.
    fn restore(self, clipboard: &mut Clipboard) -> Result<(), String> {
        match self {
            Self::Text(text) => clipboard.set_text(text),
            Self::Picture(picture) => clipboard.set_image(picture),
            Self::Nothing => Ok(()),
        }
        .map_err(clipboard_error)
    }
}

/// Reacts to the requests to bring the selected text or a part of the screen.
pub fn connect(window: &AppWindow, conversing: Conversing) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let shared: Conversing = conversing.clone();
    window.on_grab_selection(move || {
        if window_handle.upgrade().is_some_and(|window: AppWindow| {
            !window.get_busy() && window.get_voice_mode() == VoiceMode::Idle
        }) {
            grab_selection(window_handle.clone(), shared.clone());
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let snipping: Rc<Cell<bool>> = Rc::default();
    window.on_grab_screen(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if window.get_busy() || window.get_voice_mode() != VoiceMode::Idle || snipping.get() {
            return;
        }
        snip(&window, conversing.clone(), snipping.clone());
    });
}

/// Copies the selection away from the interface thread and offers it.
fn grab_selection(window: Weak<AppWindow>, conversing: Conversing) {
    thread::spawn(move || {
        let copied: Result<(String, i32), String> = copy_selection();
        let _ = window.upgrade_in_event_loop(move |window: AppWindow| match copied {
            Ok((text, source)) => {
                lock(&conversing.session).selection_source = source;
                offer(
                    &window,
                    &conversing,
                    Attachment {
                        name: SELECTION_NAME.to_string(),
                        path: SELECTION_NAME.to_string(),
                        content: Content::Text(text),
                    },
                );
            }
            Err(message) => {
                window.set_error_text(message.into());
                window.invoke_show_mini();
            }
        });
    });
}

/// Presses Ctrl + C in the application in front and returns what it copies and the handle of
/// its window, leaving the clipboard with the text or picture it had.
fn copy_selection() -> Result<(String, i32), String> {
    wait_for_released_keys();
    let source: i32 = unsafe { GetForegroundWindow() }.0 as i32;
    let mut clipboard: Clipboard = Clipboard::new().map_err(clipboard_error)?;
    let saved: Saved = Saved::of(&mut clipboard);
    let before: u32 = unsafe { GetClipboardSequenceNumber() };
    press_with_control(VK_C);
    if !wait_for_clipboard(before, COPY_TIMEOUT) {
        return Err("Select some text first".to_string());
    }
    let copied: Result<String, arboard::Error> = clipboard.get_text();
    saved.restore(&mut clipboard)?;
    copied
        .ok()
        .filter(|text: &String| !text.trim().is_empty())
        .map(|text: String| (text, source))
        .ok_or_else(|| "Select some text first".to_string())
}

/// Pastes `reply` over the selection of the window with the handle `source`, away from the
/// interface thread, and reports in the mini window if it cannot.
pub fn replace_selection(window: Weak<AppWindow>, source: i32, reply: String) {
    thread::spawn(move || {
        if let Err(message) = paste_into(source, without_fence(&reply)) {
            let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
                window.set_error_text(message.into());
                window.invoke_show_mini();
            });
        }
    });
}

/// Brings a window to the front and pastes `text` in it, leaving the clipboard with the text
/// or picture it had.
fn paste_into(source: i32, text: &str) -> Result<(), String> {
    let target: HWND = HWND(source as isize as *mut c_void);
    let focused: bool = unsafe { SetForegroundWindow(target) }.as_bool();
    thread::sleep(SETTLE_TIME);
    if !focused || unsafe { GetForegroundWindow() } != target {
        return Err("Could not return to the application of the selection".to_string());
    }
    wait_for_released_keys();
    let mut clipboard: Clipboard = Clipboard::new().map_err(clipboard_error)?;
    let saved: Saved = Saved::of(&mut clipboard);
    clipboard.set_text(text).map_err(clipboard_error)?;
    press_with_control(VK_V);
    thread::sleep(SETTLE_TIME);
    saved.restore(&mut clipboard)
}

/// The content of a reply that is a single block of code, or else the whole reply.
fn without_fence(reply: &str) -> &str {
    let reply: &str = reply.trim();
    reply
        .strip_prefix("```")
        .and_then(|rest: &str| rest.strip_suffix("```"))
        .filter(|block: &&str| !block.contains("```"))
        .and_then(|block: &str| block.split_once('\n'))
        .map_or(reply, |(_, content): (&str, &str)| content.trim_end())
}

/// Describes a failure of the clipboard.
fn clipboard_error(error: arboard::Error) -> String {
    format!("Could not use the clipboard: {error}")
}

/// Waits until the modifier keys are up, so that they do not change the copy shortcut.
fn wait_for_released_keys() {
    let started: Instant = Instant::now();
    let held = || {
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|key: &VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
    };
    while held() && started.elapsed() < RELEASE_TIMEOUT {
        thread::sleep(POLL_INTERVAL);
    }
}

/// Sends Ctrl and a letter to the application in front.
fn press_with_control(letter: VIRTUAL_KEY) {
    let key = |code: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let presses: [INPUT; 4] = [
        key(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        key(letter, KEYBD_EVENT_FLAGS(0)),
        key(letter, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(&presses, size_of::<INPUT>() as i32);
    }
}

/// Waits for the clipboard to change from the state `before`, and tells whether it did.
fn wait_for_clipboard(before: u32, timeout: Duration) -> bool {
    let started: Instant = Instant::now();
    while unsafe { GetClipboardSequenceNumber() } == before {
        if started.elapsed() >= timeout {
            return false;
        }
        thread::sleep(POLL_INTERVAL);
    }
    thread::sleep(POLL_INTERVAL);
    true
}

/// Gets Koi out of the way, opens the snipping tool of Windows and offers what the user
/// cuts out, if they do.
fn snip(window: &AppWindow, conversing: Conversing, snipping: Rc<Cell<bool>>) {
    let before: u32 = unsafe { GetClipboardSequenceNumber() };
    window.invoke_step_aside(true);
    if let Err(error) = Command::new("explorer").arg(SNIPPING_ADDRESS).spawn() {
        window.invoke_step_aside(false);
        window.set_error_text(format!("Could not open the snipping tool: {error}").into());
        return;
    }
    snipping.set(true);
    let window_handle: Weak<AppWindow> = window.as_weak();
    let spawned: Result<slint::JoinHandle<()>, slint::EventLoopError> =
        slint::spawn_local(async move {
            let picture: Option<ImageData<'static>> = conversing
                .runtime()
                .spawn_blocking(move || clipped_picture(before))
                .await
                .ok()
                .flatten();
            snipping.set(false);
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            window.invoke_step_aside(false);
            match picture.map(attach::pasted) {
                Some(Ok(attachment)) => offer(
                    &window,
                    &conversing,
                    Attachment {
                        name: CLIP_NAME.to_string(),
                        path: CLIP_NAME.to_string(),
                        ..attachment
                    },
                ),
                Some(Err(message)) => window.set_error_text(message.into()),
                None => {}
            }
        });
    if let Err(error) = spawned {
        window.set_error_text(format!("Could not wait for the snip: {error}").into());
    }
}

/// The picture that reaches the clipboard after the state `before`, if one does in time.
fn clipped_picture(before: u32) -> Option<ImageData<'static>> {
    if !wait_for_clipboard(before, SNIP_TIMEOUT) {
        return None;
    }
    Clipboard::new().ok()?.get_image().ok()
}

/// Attaches what was brought to the next message, in place of what was brought before, and
/// shows the mini window with the usual questions as buttons.
fn offer(window: &AppWindow, conversing: &Conversing, attachment: Attachment) {
    let mut session: MutexGuard<'_, Session> = lock(&conversing.session);
    session.attachments.retain(|attached: &Attachment| {
        attached.name != SELECTION_NAME && attached.name != CLIP_NAME
    });
    if session.attachments.len() < MAX_ATTACHMENTS {
        session.attachments.push(attachment);
    }
    attach::show(window, &session.attachments);
    drop(session);
    let language: &str = language_at(window.global::<Preferences>().get_language_index());
    let questions: Vec<String> = QUESTIONS
        .iter()
        .map(|question: &&'static str| translate(language, "Grab", question).to_string())
        .collect();
    window.set_error_text(Default::default());
    show_options(window, questions);
    window.invoke_show_mini();
}
