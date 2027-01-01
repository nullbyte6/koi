//! Brings the text selected in any application, or a part of the screen, to the mini window
//! to ask about it.

use std::cell::Cell;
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
        let copied: Result<String, String> = copy_selection();
        let _ = window.upgrade_in_event_loop(move |window: AppWindow| match copied {
            Ok(text) => offer(
                &window,
                &conversing,
                Attachment {
                    name: SELECTION_NAME.to_string(),
                    path: SELECTION_NAME.to_string(),
                    content: Content::Text(text),
                },
            ),
            Err(message) => {
                window.set_error_text(message.into());
                window.invoke_show_mini();
            }
        });
    });
}

/// Presses Ctrl + C in the application in front and returns what it copies, leaving the
/// clipboard with the text or picture it had.
fn copy_selection() -> Result<String, String> {
    let describe = |error: arboard::Error| format!("Could not use the clipboard: {error}");
    wait_for_released_keys();
    let mut clipboard: Clipboard = Clipboard::new().map_err(describe)?;
    let previous_text: Option<String> = clipboard.get_text().ok();
    let previous_picture: Option<ImageData<'static>> = if previous_text.is_none() {
        clipboard.get_image().ok()
    } else {
        None
    };
    let before: u32 = unsafe { GetClipboardSequenceNumber() };
    press_copy();
    if !wait_for_clipboard(before, COPY_TIMEOUT) {
        return Err("Select some text first".to_string());
    }
    let copied: Result<String, arboard::Error> = clipboard.get_text();
    if let Some(text) = previous_text {
        clipboard.set_text(text).map_err(describe)?;
    } else if let Some(picture) = previous_picture {
        clipboard.set_image(picture).map_err(describe)?;
    }
    copied
        .ok()
        .filter(|text: &String| !text.trim().is_empty())
        .ok_or_else(|| "Select some text first".to_string())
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

/// Sends Ctrl + C to the application in front.
fn press_copy() {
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
        key(VK_C, KEYBD_EVENT_FLAGS(0)),
        key(VK_C, KEYEVENTF_KEYUP),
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
