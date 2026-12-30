//! Dictation and the live mode: connects the microphone and Whisper to the window.

mod echo;
mod live;
mod wake;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use koi::audio::{Clip, Recorder};
use koi::transcribe::Transcriber;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::{AppWindow, Conversing, LiveState, VoiceMode};

/// Bars of the live meter shown while recording.
const METER_BARS: usize = 64;

/// Pause between updates of the meter.
const REFRESH_INTERVAL: Duration = Duration::from_millis(60);

/// Recordings shorter than this, in seconds, are discarded.
const MIN_SECONDS: f32 = 0.4;

/// Recordings are finished automatically at this length, in seconds.
const MAX_SECONDS: f32 = 300.0;

/// Loudness of the meter from which someone is taken to be speaking.
const LOUD_LEVEL: f32 = 0.15;

/// Recording and transcription state, owned by the interface thread.
struct Voice {
    conversing: Conversing,
    transcriber: Arc<Transcriber>,
    recorder: RefCell<Option<Recorder>>,
    levels: RefCell<VecDeque<f32>>,
    dictation: Arc<AtomicU64>,
    meter: Timer,
}

/// Wires the dictation and live controls of the window.
pub fn connect(window: &AppWindow, conversing: Conversing, transcriber: Arc<Transcriber>) -> Timer {
    let voice: Rc<Voice> = Rc::new(Voice {
        conversing,
        transcriber,
        recorder: RefCell::new(None),
        levels: RefCell::new(VecDeque::new()),
        dictation: Arc::new(AtomicU64::new(0)),
        meter: Timer::default(),
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    window.on_dictate(move || {
        if let Some(window) = handle.upgrade() {
            start_recording(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    window.on_finish_recording(move || {
        if let Some(window) = handle.upgrade() {
            finish_recording(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    window.on_cancel_recording(move || {
        if let Some(window) = handle.upgrade() {
            shared.meter.stop();
            shared.recorder.take();
            shared.dictation.fetch_add(1, Ordering::Relaxed);
            window.set_voice_mode(VoiceMode::Idle);
        }
    });

    let live: Rc<live::Live> = live::connect(window, voice.clone());
    wake::watch(window, voice, live)
}

/// Opens the microphone and starts drawing the meter.
fn start_recording(window: &AppWindow, voice: &Rc<Voice>) {
    if window.get_voice_mode() != VoiceMode::Idle || window.get_live() != LiveState::Off {
        return;
    }
    if window.get_busy() {
        window.invoke_stop();
    }
    voice.conversing.hush();
    let recorder: Recorder = match Recorder::start() {
        Ok(recorder) => recorder,
        Err(message) => {
            window.set_error_text(format!("Could not record: {message}").into());
            return;
        }
    };
    voice.recorder.replace(Some(recorder));
    voice.levels.replace(VecDeque::from(vec![0.0; METER_BARS]));
    window.set_error_text(SharedString::new());
    window.set_recording_time("0:00".into());
    window.set_voice_mode(VoiceMode::Dictation);

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    voice
        .meter
        .start(TimerMode::Repeated, REFRESH_INTERVAL, move || {
            if let Some(window) = handle.upgrade() {
                refresh_meter(&window, &shared);
            }
        });
}

/// Adds the current loudness to the meter and updates the elapsed time.
fn refresh_meter(window: &AppWindow, voice: &Rc<Voice>) {
    let Some((level, seconds)) = voice
        .recorder
        .borrow()
        .as_ref()
        .map(|recorder: &Recorder| (recorder.level(), recorder.seconds()))
    else {
        return;
    };
    let mut levels: std::cell::RefMut<'_, VecDeque<f32>> = voice.levels.borrow_mut();
    levels.pop_front();
    levels.push_back(level);
    let bars: Vec<f32> = levels.iter().copied().collect();
    drop(levels);

    window.set_levels(ModelRc::new(VecModel::from(bars)));
    window.set_recording_time(clock(seconds).into());
    if seconds >= MAX_SECONDS {
        finish_recording(window, voice);
    }
}

/// Closes the microphone and writes the dictated text.
fn finish_recording(window: &AppWindow, voice: &Rc<Voice>) {
    voice.meter.stop();
    let Some(recorder) = voice.recorder.take() else {
        return;
    };
    let clip: Clip = recorder.finish();
    if clip.seconds() < MIN_SECONDS || clip.is_silent() {
        window.set_voice_mode(VoiceMode::Idle);
        window.set_error_text("Nothing was heard in the recording".into());
        return;
    }
    window.set_voice_mode(VoiceMode::Transcribing);
    write_dictation(window, voice, clip);
}

/// Transcribes the clip and appends the text to the prompt, unless cancelled meanwhile.
fn write_dictation(window: &AppWindow, voice: &Rc<Voice>, clip: Clip) {
    let ticket: u64 = voice.dictation.fetch_add(1, Ordering::Relaxed) + 1;
    let current: Arc<AtomicU64> = voice.dictation.clone();
    let transcriber: Arc<Transcriber> = voice.transcriber.clone();
    let handle: Weak<AppWindow> = window.as_weak();
    voice.conversing.runtime().spawn_blocking(move || {
        let transcript: Result<String, String> = transcriber.transcribe(&clip);
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            if current.load(Ordering::Relaxed) != ticket {
                return;
            }
            window.set_voice_mode(VoiceMode::Idle);
            match transcript {
                Ok(text) => {
                    let written: SharedString = window.get_prompt();
                    let joined: String = format!("{} {text}", written.trim_end());
                    window.set_prompt(joined.trim().into());
                    window.invoke_focus_prompt();
                }
                Err(message) => {
                    window.set_error_text(format!("Could not transcribe: {message}").into());
                }
            }
        });
    });
}

/// Formats a duration as minutes and seconds.
fn clock(seconds: f32) -> String {
    let total: u32 = seconds.round() as u32;
    format!("{}:{:02}", total / 60, total % 60)
}
