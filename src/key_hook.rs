//! Keyboard hook with which Koi takes over shortcuts of Windows that cannot be registered,
//! such as Win+X, leaving alone the ones that Windows or the other applications need. It also
//! tells whether the key to talk is held.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KBDLLHOOKSTRUCT,
    MSG, SetWindowsHookExW, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Combinations that Koi never takes: those that switch windows, lock, open the security
/// screen, the task manager, the Start menu or the accessibility options, and those that
/// edit text everywhere.
const RESERVED: [&str; 20] = [
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Ctrl+Alt+Tab",
    "Super+Tab",
    "Alt+Escape",
    "Alt+F4",
    "Ctrl+Escape",
    "Ctrl+Shift+Escape",
    "Ctrl+Alt+Delete",
    "Super+L",
    "Super+D",
    "Super+U",
    "Ctrl+A",
    "Ctrl+C",
    "Ctrl+V",
    "Ctrl+X",
    "Ctrl+Z",
    "Ctrl+Y",
    "Ctrl+S",
    "Ctrl+W",
];

/// Virtual key that means nothing, pressed so that releasing the Windows key after a taken
/// shortcut does not open the Start menu.
const UNUSED_KEY: u16 = 0xE8;

/// Keys with a name, besides letters, digits and function keys.
const NAMED_KEYS: [(u16, &str); 7] = [
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x20, "Space"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
];

/// A key and the modifiers held with it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Combination {
    control: bool,
    alt: bool,
    shift: bool,
    pub windows: bool,
    key: u16,
}

impl Combination {
    /// Reads a combination written such as `Ctrl+Super+X`, if the hook knows its key.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let name: &str = parts.pop()?;
        let key: u16 = (0..=0xFF)
            .find(|key: &u16| key_name(*key).is_some_and(|known: String| known == name))?;
        Some(Self {
            control: parts.contains(&"Ctrl"),
            alt: parts.contains(&"Alt"),
            shift: parts.contains(&"Shift"),
            windows: parts.contains(&"Super"),
            key,
        })
    }

    /// The combination as `parse` reads it.
    fn text(&self) -> Option<String> {
        let modifiers: [(bool, &str); 4] = [
            (self.control, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.windows, "Super"),
        ];
        let mut parts: Vec<String> = modifiers
            .iter()
            .filter(|(held, _): &&(bool, &str)| *held)
            .map(|(_, modifier): &(bool, &str)| modifier.to_string())
            .collect();
        parts.push(key_name(self.key)?);
        Some(parts.join("+"))
    }
}

/// Whether a combination is one that Koi must not take.
pub fn is_reserved(keys: &str) -> bool {
    RESERVED
        .iter()
        .any(|reserved: &&str| reserved.eq_ignore_ascii_case(keys))
}

/// Name of a virtual key.
fn key_name(key: u16) -> Option<String> {
    match key {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key.into()).map(String::from),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => NAMED_KEYS
            .iter()
            .find(|(named, _): &&(u16, &str)| *named == key)
            .map(|(_, name): &(u16, &str)| name.to_string()),
    }
}

/// What the hook tells.
pub enum Event {
    Pressed,
    Recorded(String),
}

/// What the hook looks for. `swallowed` is the key whose release it still has to hide.
struct State {
    target: Option<Combination>,
    recording: bool,
    swallowed: Option<u16>,
}

static STATE: Mutex<State> = Mutex::new(State {
    target: None,
    recording: false,
    swallowed: None,
});

static LISTENER: OnceLock<Box<dyn Fn(Event) + Send + Sync>> = OnceLock::new();

static STARTED: OnceLock<Result<(), String>> = OnceLock::new();

/// The state of the hook, usable even if a panic left the lock poisoned.
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets who hears the hook. Only the first call counts.
pub fn listen(listener: impl Fn(Event) + Send + Sync + 'static) {
    LISTENER.get_or_init(|| Box::new(listener));
}

/// Takes a combination for Koi, or none.
pub fn take(target: Option<Combination>) -> Result<(), String> {
    if target.is_some() {
        start()?;
    }
    state().target = target;
    Ok(())
}

/// Starts or stops reporting the combinations with the Windows key pressed in Koi, which
/// Windows would otherwise act on before Koi could read them.
pub fn record(recording: bool) -> Result<(), String> {
    if recording {
        start()?;
    }
    state().recording = recording;
    Ok(())
}

/// Installs the hook the first time it is needed, on a thread of its own so that a busy
/// interface does not delay the keyboard.
fn start() -> Result<(), String> {
    STARTED
        .get_or_init(|| {
            let (report, installed): (mpsc::Sender<Result<(), String>>, mpsc::Receiver<_>) =
                mpsc::channel();
            thread::spawn(move || serve(&report));
            installed
                .recv()
                .map_err(|error: mpsc::RecvError| error.to_string())?
        })
        .clone()
}

/// Installs the hook and waits on the messages that Windows needs to call it.
fn serve(report: &mpsc::Sender<Result<(), String>>) {
    let hook: windows::core::Result<_> =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) };
    let installed: Result<(), String> = hook
        .map(|_| ())
        .map_err(|error: windows::core::Error| error.to_string());
    let failed: bool = installed.is_err();
    if report.send(installed).is_err() || failed {
        return;
    }
    let mut message: MSG = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
}

/// Called by Windows for every key, before anything else acts on it.
unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        let event: &KBDLLHOOKSTRUCT = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        let key: u16 = event.vkCode as u16;
        let taken: bool = match message.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => press(key),
            WM_KEYUP | WM_SYSKEYUP => release(key),
            _ => false,
        };
        if taken {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

/// Handles a key going down and tells whether it must be hidden from everyone else.
fn press(key: u16) -> bool {
    let mut state: MutexGuard<'static, State> = state();
    if state.swallowed == Some(key) {
        return true;
    }
    let pressed: Combination = Combination {
        control: is_down(VK_CONTROL),
        alt: is_down(VK_MENU),
        shift: is_down(VK_SHIFT),
        windows: is_down(VK_LWIN) || is_down(VK_RWIN),
        key,
    };
    let Some(keys) = pressed.text() else {
        return false;
    };
    let event: Event = if state.recording && pressed.windows && is_in_front() {
        if is_reserved(&keys) {
            return false;
        }
        state.recording = false;
        Event::Recorded(keys)
    } else if state.target == Some(pressed) {
        Event::Pressed
    } else {
        return false;
    };
    state.swallowed = Some(key);
    drop(state);
    if pressed.windows {
        press_unused_key();
    }
    if let Some(listener) = LISTENER.get() {
        listener(event);
    }
    true
}

/// Handles a key going up and tells whether it must be hidden, as its press was.
fn release(key: u16) -> bool {
    let mut state: MutexGuard<'static, State> = state();
    let taken: bool = state.swallowed == Some(key);
    if taken {
        state.swallowed = None;
    }
    taken
}

/// Whether the key that is held to talk is down with Koi in front. Along with Ctrl it is part
/// of a shortcut instead.
pub fn is_talk_key_held() -> bool {
    is_down(VK_SHIFT) && !is_down(VK_CONTROL) && is_in_front()
}

/// Whether a key is held down.
fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0.into()) < 0 }
}

/// Whether the window in front is one of Koi.
fn is_in_front() -> bool {
    let mut process: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        process == GetCurrentProcessId()
    }
}

/// Presses and releases the key that means nothing.
fn press_unused_key() {
    let input = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(UNUSED_KEY),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs: [INPUT; 2] = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}
