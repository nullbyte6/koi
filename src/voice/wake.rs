//! Barge-in: while enabled, listens for the name of Koi, which silences it and takes
//! what the user says next. Everything is transcribed on this computer and discarded.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use koi::audio::{Clip, Recorder};
use slint::{ComponentHandle, Timer, TimerMode, Weak};

use super::{LOUD_LEVEL, Voice, send_note, start_recording};
use crate::{AppWindow, LiveState, Preferences, VoiceMode};

/// Ways in which the transcription writes the name.
const NAMES: [&str; 4] = ["koi", "coi", "coy", "koy"];

/// Words from which an utterance holds a request besides the name.
const REQUEST_WORDS: usize = 3;

/// Pause between looks at the microphone.
const TICK: Duration = Duration::from_millis(100);

/// Quiet looks that end an utterance.
const PAUSE_TICKS: u32 = 7;

/// Longest utterance examined at once, in seconds.
const LONGEST: f32 = 6.0;

/// Audio kept from before the speech starts, so that its first sound is not lost.
const LEAD: f32 = 0.5;

/// What was said, once transcribed.
type Heard = (Clip, String);

/// State of the microphone that waits for the name.
struct Listener {
    voice: Rc<Voice>,
    recorder: RefCell<Option<Recorder>>,
    speaking: Cell<bool>,
    quiet: Cell<u32>,
    transcribing: Cell<bool>,
    failed: Cell<bool>,
    results: Sender<Heard>,
    heard: Receiver<Heard>,
}

impl Listener {
    /// Opens or closes the microphone as needed and examines what it captured.
    fn tick(&self, window: &AppWindow) {
        if let Ok((clip, text)) = self.heard.try_recv() {
            self.transcribing.set(false);
            self.answer(window, clip, &text);
        }
        let wanted: bool = window.global::<Preferences>().get_listening()
            && window.get_live() == LiveState::Off
            && window.get_voice_mode() == VoiceMode::Idle
            && window.get_playing_note() < 0;
        if !wanted {
            self.recorder.take();
            self.speaking.set(false);
            if !window.global::<Preferences>().get_listening() {
                self.failed.set(false);
            }
            return;
        }
        if self.recorder.borrow().is_none() && !self.failed.get() {
            self.open(window);
        }
        self.examine();
    }

    /// Opens the microphone, reporting a failure only once.
    fn open(&self, window: &AppWindow) {
        match Recorder::start() {
            Ok(recorder) => {
                self.recorder.replace(Some(recorder));
            }
            Err(message) => {
                self.failed.set(true);
                window.set_error_text(format!("Could not listen: {message}").into());
            }
        }
    }

    /// Cuts the captured audio into utterances and sends each one to be transcribed.
    fn examine(&self) {
        let recorder: std::cell::Ref<'_, Option<Recorder>> = self.recorder.borrow();
        let Some(recorder) = recorder.as_ref() else {
            return;
        };
        if recorder.level() > LOUD_LEVEL {
            self.speaking.set(true);
            self.quiet.set(0);
        } else {
            self.quiet.set(self.quiet.get() + 1);
        }
        if !self.speaking.get() {
            recorder.keep_last(LEAD);
        } else if self.quiet.get() >= PAUSE_TICKS || recorder.seconds() >= LONGEST {
            self.speaking.set(false);
            self.transcribe(recorder.drain());
        }
    }

    /// Transcribes one utterance in the background, skipping it if one is in progress.
    fn transcribe(&self, clip: Clip) {
        if self.transcribing.replace(true) {
            return;
        }
        let transcriber: std::sync::Arc<koi::transcribe::Transcriber> =
            self.voice.transcriber.clone();
        let results: Sender<Heard> = self.results.clone();
        self.voice.conversing.runtime().spawn_blocking(move || {
            let text: String = transcriber.spot(&clip).unwrap_or_default();
            let _ = results.send((clip, text));
        });
    }

    /// If the name was said, silences Koi and takes the request.
    fn answer(&self, window: &AppWindow, clip: Clip, text: &str) {
        let called: bool = text
            .to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .any(|word: &str| NAMES.contains(&word));
        if !called
            || window.get_voice_mode() != VoiceMode::Idle
            || self.voice.conversing.speaker.named_itself_recently()
        {
            return;
        }
        self.recorder.take();
        if window.get_busy() {
            window.invoke_stop();
        }
        self.voice.conversing.hush();
        if text.split_whitespace().count() >= REQUEST_WORDS {
            send_note(window, &self.voice, clip);
        } else {
            start_recording(window, &self.voice, VoiceMode::Note);
            self.voice.hands_free.set(Some((false, 0)));
        }
    }
}

/// Starts looking for the name; the returned timer must be kept alive.
pub(super) fn watch(window: &AppWindow, voice: Rc<Voice>) -> Timer {
    let (results, heard): (Sender<Heard>, Receiver<Heard>) = mpsc::channel();
    let listener: Listener = Listener {
        voice,
        recorder: RefCell::new(None),
        speaking: Cell::new(false),
        quiet: Cell::new(0),
        transcribing: Cell::new(false),
        failed: Cell::new(false),
        results,
        heard,
    };
    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, TICK, move || {
        if let Some(window) = handle.upgrade() {
            listener.tick(&window);
        }
    });
    timer
}
