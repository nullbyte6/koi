//! Reads a reply aloud when the user asks for it, which is the only time Koi speaks it, and
//! shows below the reply how far it got.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use koi::math;
use koi::speech::{Sentences, Speaker};
use slint::{ComponentHandle, Model, Timer, TimerMode, Weak};

use crate::{AppWindow, ChatEntry};

/// How often the progress of the voice is shown.
const REFRESH: Duration = Duration::from_millis(100);

/// Silence after which the voice is taken not to be going to sound any more.
const PATIENCE: Duration = Duration::from_secs(30);

/// The reply that is being read.
struct Reading {
    row: usize,
    sentences: usize,
    spoken: usize,
    stops: usize,
    heard_at: Instant,
}

impl Reading {
    /// Notes what the voice has said and tells whether the reading is over, either because
    /// it ended or because something else silenced it.
    fn is_over(&mut self, speaker: &Speaker) -> bool {
        let spoken: usize = speaker.spoken();
        if speaker.is_playing() || spoken != self.spoken {
            self.heard_at = Instant::now();
        }
        self.spoken = spoken;
        let ended: bool = spoken >= self.sentences && !speaker.is_playing();
        ended || speaker.stops() != self.stops || self.heard_at.elapsed() > PATIENCE
    }
}

/// Reads a reply when the user presses the button below it, and silences it when the
/// button is pressed again. The progress is shown while the returned timer lives.
pub fn connect(window: &AppWindow, speaker: Speaker) -> Timer {
    let reading: Rc<RefCell<Option<Reading>>> = Rc::default();
    let window_handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<RefCell<Option<Reading>>> = reading.clone();
    let voice: Speaker = speaker.clone();
    window.on_read_aloud(move |row: i32| {
        if let Some(window) = window_handle.upgrade()
            && let Ok(row) = usize::try_from(row)
        {
            toggle(&window, &voice, &mut shared.borrow_mut(), row);
        }
    });
    let window_handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, REFRESH, move || {
        if let Some(window) = window_handle.upgrade() {
            refresh(&window, &speaker, &mut reading.borrow_mut());
        }
    });
    timer
}

/// Silences the reply at `row` if it is being read, or else starts reading it.
fn toggle(window: &AppWindow, speaker: &Speaker, reading: &mut Option<Reading>, row: usize) {
    let repeated: bool = reading
        .as_ref()
        .is_some_and(|current: &Reading| current.row == row);
    speaker.stop();
    *reading = None;
    if !repeated && let Some(entry) = window.get_entries().row_data(row) {
        let sentences: usize = read(speaker, &entry);
        *reading = (sentences > 0).then(|| Reading {
            row,
            sentences,
            spoken: 0,
            stops: speaker.stops(),
            heard_at: Instant::now(),
        });
    }
    refresh(window, speaker, reading);
}

/// Shows which reply is being read and how much of it, forgetting it once it is over.
fn refresh(window: &AppWindow, speaker: &Speaker, reading: &mut Option<Reading>) {
    if reading
        .as_mut()
        .is_some_and(|current: &mut Reading| current.is_over(speaker))
    {
        *reading = None;
    }
    let (row, progress): (i32, f32) = reading.as_ref().map_or((-1, 0.0), |current: &Reading| {
        let progress: f32 = current.spoken as f32 / current.sentences as f32;
        (current.row as i32, progress)
    });
    window.set_reading_row(row);
    window.set_reading_progress(progress);
}

/// Queues the sentences of a message, leaving out its blocks of code, and counts them.
fn read(speaker: &Speaker, entry: &ChatEntry) -> usize {
    let mut sentences: Sentences = Sentences::default();
    let mut ready: Vec<String> = sentences.push(&math::readable(&entry.content));
    ready.extend(sentences.flush());
    let count: usize = ready.len();
    for sentence in ready {
        speaker.say(sentence);
    }
    count
}
