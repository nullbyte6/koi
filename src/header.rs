//! The header of an empty chat: a greeting, which follows the holidays and the time of day,
//! or a fun fact, taken from those of Koi and those that the user writes in `facts.txt`, one
//! per line.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use koi::settings::{Header, language_at};
use koi::translation::translate;
use slint::{ComponentHandle, Model, SharedString, Timer, TimerMode, Weak};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::{AppWindow, Preferences};

/// Pause between updates of the greeting, which changes with the date and the time.
const UPDATE_INTERVAL: Duration = Duration::from_secs(60);

/// The greeting of a holiday that falls on the same date every year.
fn holiday(month: u16, day: u16) -> Option<&'static str> {
    match (month, day) {
        (12, 31) | (1, 1) => Some("Happy New Year"),
        (12, 24) | (12, 25) => Some("Have a Merry Christmas"),
        (10, 31) => Some("Happy Halloween"),
        _ => None,
    }
}

/// The greeting of the time of day.
fn time_of_day(hour: u16) -> &'static str {
    match hour {
        5..12 => "Good morning",
        12..20 => "Good afternoon",
        _ => "Good evening",
    }
}

/// The greeting of this moment, with the nickname of the user if there is one. Outside the
/// holidays, `chance` picks between welcoming the user back and the time of day.
fn greeting(window: &AppWindow, chance: usize) -> SharedString {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    let language: &str = language_at(preferences.get_language_index());
    let now: SYSTEMTIME = unsafe { GetLocalTime() };
    let words: &str = match holiday(now.wMonth, now.wDay) {
        Some(holiday) => translate(language, "Header", holiday),
        None if chance.is_multiple_of(2) => translate(language, "Welcome", "Welcome back"),
        None => translate(language, "Header", time_of_day(now.wHour)),
    };
    let nickname: SharedString = preferences.get_nickname();
    let text: String = match nickname.trim() {
        "" => translate(language, "Header", "{greeting}!").replace("{greeting}", words),
        name => translate(language, "Header", "{greeting}, {name}!")
            .replace("{greeting}", words)
            .replace("{name}", name),
    };
    text.into()
}

/// The fact that `chance` picks.
fn fun_fact(window: &AppWindow, file: &Path, chance: usize) -> SharedString {
    let own: String = fs::read_to_string(file).unwrap_or_default();
    let facts: Vec<SharedString> = window
        .get_fun_facts()
        .iter()
        .chain(
            own.lines()
                .map(str::trim)
                .filter(|line: &&str| !line.is_empty())
                .map(SharedString::from),
        )
        .collect();
    if facts.is_empty() {
        return SharedString::default();
    }
    facts[chance % facts.len()].clone()
}

/// The kind of header that the user chose.
fn chosen_header(window: &AppWindow) -> Option<Header> {
    let index: i32 = window.global::<Preferences>().get_header_index();
    usize::try_from(index)
        .ok()
        .and_then(|index: usize| Header::ALL.get(index))
        .copied()
}

/// Puts on the window the chosen header, as picked by `chance`.
fn show(window: &AppWindow, file: &Path, chance: usize) {
    let text: SharedString = match chosen_header(window) {
        Some(Header::Greeting) => greeting(window, chance),
        Some(Header::FunFact) => fun_fact(window, file, chance),
        Some(Header::Hidden) | None => SharedString::default(),
    };
    window.set_header_text(text);
}

/// A number that differs from one call to the next.
fn new_chance() -> usize {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time: Duration| time.subsec_nanos() as usize / 100)
}

/// Shows a header now, another every time the window asks for one and keeps the greeting up
/// to date. The timer must be kept alive.
pub fn connect(window: &AppWindow, file: PathBuf) -> Timer {
    let chance: Rc<Cell<usize>> = Rc::new(Cell::new(new_chance()));
    show(window, &file, chance.get());

    let handle: Weak<AppWindow> = window.as_weak();
    let picked: Rc<Cell<usize>> = chance.clone();
    let facts: PathBuf = file.clone();
    window.on_next_header(move || {
        if let Some(window) = handle.upgrade() {
            picked.set(new_chance());
            show(&window, &facts, picked.get());
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let picked: Rc<Cell<usize>> = chance.clone();
    let facts: PathBuf = file.clone();
    window.on_refresh_header(move || {
        if let Some(window) = handle.upgrade() {
            show(&window, &facts, picked.get());
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, UPDATE_INTERVAL, move || {
        if let Some(window) = handle.upgrade()
            && chosen_header(&window) == Some(Header::Greeting)
        {
            show(&window, &file, chance.get());
        }
    });
    timer
}
