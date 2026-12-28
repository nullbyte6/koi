//! Narrator: Koi reads aloud the controls under the pointer and the keys that are pressed.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use koi::settings::Settings;
use koi::speech::Speaker;
use slint::platform::Key;
use slint::{ComponentHandle, SharedString, Timer, TimerMode, Weak};

use crate::{AppWindow, Narrator};

/// Time the pointer must rest before a label is read, so that passing over is silent.
const REST: Duration = Duration::from_millis(350);

/// What the narrator needs to speak.
struct Reader {
    settings: Rc<RefCell<Settings>>,
    speaker: Speaker,
    pending: Timer,
}

impl Reader {
    /// Reads `text` shortly, replacing whatever was about to be read.
    ///
    /// Nothing is read while the narrator is off or a reply is in progress.
    fn read(self: &Rc<Self>, window: &AppWindow, text: String) {
        if !self.settings.borrow().narrator || window.get_busy() {
            return;
        }
        let reader: Rc<Self> = self.clone();
        self.pending.start(TimerMode::SingleShot, REST, move || {
            reader.speaker.stop();
            reader.speaker.say(text.clone());
        });
    }
}

/// Reads what the controls and the keyboard announce.
pub fn connect(window: &AppWindow, settings: Rc<RefCell<Settings>>, speaker: Speaker) {
    let reader: Rc<Reader> = Rc::new(Reader {
        settings,
        speaker,
        pending: Timer::default(),
    });
    let narrator: Narrator<'_> = window.global::<Narrator>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Reader> = reader.clone();
    narrator.on_announce(move |label: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.read(&window, label.to_string());
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    narrator.on_announce_key(move |key: SharedString, control: bool| {
        if let (Some(window), Some(name)) = (handle.upgrade(), key_name(&key)) {
            let prefix: &str = if control { "Control " } else { "" };
            reader.read(&window, format!("{prefix}{name}"));
        }
    });
}

/// Spoken name of a key, or `None` for the modifiers that only accompany another.
fn key_name(key: &str) -> Option<String> {
    let is = |named: Key| -> bool { key == SharedString::from(named).as_str() };
    let names: [(Key, &str); 10] = [
        (Key::Return, "Enter"),
        (Key::Escape, "Escape"),
        (Key::Backspace, "Backspace"),
        (Key::Delete, "Delete"),
        (Key::Tab, "Tab"),
        (Key::Space, "Space"),
        (Key::UpArrow, "Up arrow"),
        (Key::DownArrow, "Down arrow"),
        (Key::LeftArrow, "Left arrow"),
        (Key::RightArrow, "Right arrow"),
    ];
    if is(Key::Shift) || is(Key::Control) || is(Key::Alt) || is(Key::ControlR) {
        return None;
    }
    let named: Option<&str> = names
        .into_iter()
        .find(|(named, _): &(Key, &str)| is(*named))
        .map(|(_, name): (Key, &str)| name);
    Some(named.map_or_else(|| key.to_uppercase(), str::to_string))
}
