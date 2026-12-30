//! Voice notes, dictation and the live mode: connects the microphone and Whisper to the window.

mod echo;
mod live;
mod wake;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use koi::audio::{Clip, Player, Recorder};
use koi::transcribe::Transcriber;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::{AppWindow, ChatEntry, Conversing, EntryKind, LiveState, VoiceMode};

/// Bars of the live meter shown while recording.
const METER_BARS: usize = 64;

/// Bars of the waveform drawn inside a sent voice note.
const NOTE_BARS: usize = 40;

/// Pause between updates of the meter and of the playback state.
const REFRESH_INTERVAL: Duration = Duration::from_millis(60);

/// Recordings shorter than this, in seconds, are discarded.
const MIN_SECONDS: f32 = 0.4;

/// Recordings are finished automatically at this length, in seconds.
const MAX_SECONDS: f32 = 300.0;

/// Loudness of the meter from which someone is taken to be speaking.
const LOUD_LEVEL: f32 = 0.15;

/// Quiet updates of the meter that finish a recording started by calling Koi.
const HANDS_FREE_PAUSE: u32 = 25;

/// Time a recording started by calling Koi waits for speech, in seconds.
const HANDS_FREE_WAIT: f32 = 8.0;

/// Recording, playback and transcription state, owned by the interface thread.
struct Voice {
    conversing: Conversing,
    transcriber: Arc<Transcriber>,
    recorder: RefCell<Option<Recorder>>,
    levels: RefCell<VecDeque<f32>>,
    notes: RefCell<Vec<Clip>>,
    player: RefCell<Option<Player>>,
    dictation: Arc<AtomicU64>,
    meter: Timer,
    playback: Timer,
    hands_free: Cell<Option<(bool, u32)>>,
}

/// Wires the recording, dictation and playback controls of the window.
pub fn connect(window: &AppWindow, conversing: Conversing, transcriber: Arc<Transcriber>) -> Timer {
    let voice: Rc<Voice> = Rc::new(Voice {
        conversing,
        transcriber,
        recorder: RefCell::new(None),
        levels: RefCell::new(VecDeque::new()),
        notes: RefCell::new(Vec::new()),
        player: RefCell::new(None),
        dictation: Arc::new(AtomicU64::new(0)),
        meter: Timer::default(),
        playback: Timer::default(),
        hands_free: Cell::new(None),
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    window.on_record_note(move || {
        if let Some(window) = handle.upgrade()
            && !window.get_busy()
        {
            start_recording(&window, &shared, VoiceMode::Note);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    window.on_dictate(move || {
        if let Some(window) = handle.upgrade() {
            start_recording(&window, &shared, VoiceMode::Dictation);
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

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Voice> = voice.clone();
    window.on_toggle_playback(move |note: i32| {
        if let Some(window) = handle.upgrade() {
            toggle_playback(&window, &shared, note);
        }
    });
    live::connect(window, voice.clone());
    wake::watch(window, voice)
}

/// Opens the microphone and starts drawing the meter.
fn start_recording(window: &AppWindow, voice: &Rc<Voice>, mode: VoiceMode) {
    if window.get_voice_mode() != VoiceMode::Idle || window.get_live() != LiveState::Off {
        return;
    }
    stop_playback(window, voice);
    if window.get_busy() {
        window.invoke_stop();
    }
    voice.conversing.hush();
    voice.hands_free.set(None);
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
    window.set_voice_mode(mode);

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
    if seconds >= MAX_SECONDS || speech_is_over(voice, level, seconds) {
        finish_recording(window, voice);
    }
}

/// Whether a recording started by calling Koi has nothing left to wait for.
fn speech_is_over(voice: &Voice, level: f32, seconds: f32) -> bool {
    let Some((heard, quiet)) = voice.hands_free.get() else {
        return false;
    };
    let loud: bool = level > LOUD_LEVEL;
    let heard: bool = heard || loud;
    let quiet: u32 = if loud { 0 } else { quiet + 1 };
    voice.hands_free.set(Some((heard, quiet)));
    if heard {
        quiet >= HANDS_FREE_PAUSE
    } else {
        seconds >= HANDS_FREE_WAIT
    }
}

/// Closes the microphone and sends the note or writes the dictated text.
fn finish_recording(window: &AppWindow, voice: &Rc<Voice>) {
    voice.meter.stop();
    let Some(recorder) = voice.recorder.take() else {
        return;
    };
    let clip: Clip = recorder.finish();
    let mode: VoiceMode = window.get_voice_mode();
    if clip.seconds() < MIN_SECONDS || clip.is_silent() {
        window.set_voice_mode(VoiceMode::Idle);
        window.set_error_text("Nothing was heard in the recording".into());
        return;
    }
    if mode == VoiceMode::Note {
        window.set_voice_mode(VoiceMode::Idle);
        send_note(window, voice, clip);
    } else {
        window.set_voice_mode(VoiceMode::Transcribing);
        write_dictation(window, voice, clip);
    }
}

/// Shows the note in the conversation and answers what it says.
fn send_note(window: &AppWindow, voice: &Rc<Voice>, clip: Clip) {
    let note: i32 = voice.notes.borrow().len() as i32;
    let entry: ChatEntry = ChatEntry {
        kind: EntryKind::Voice,
        content: "Transcribing…".into(),
        waveform: ModelRc::new(VecModel::from(clip.waveform(NOTE_BARS))),
        duration: clock(clip.seconds()).into(),
        note,
        rating: 0,
        ..ChatEntry::default()
    };
    voice.notes.borrow_mut().push(clip.clone());

    let entries: ModelRc<ChatEntry> = window.get_entries();
    let row: usize = entries.row_count();
    if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
        model.push(entry);
    }
    voice
        .conversing
        .answer_note(window, row, clip, voice.transcriber.clone());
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

/// Plays a sent note, or stops it if it is the one already playing.
fn toggle_playback(window: &AppWindow, voice: &Rc<Voice>, note: i32) {
    let was_playing: bool = window.get_playing_note() == note;
    stop_playback(window, voice);
    if was_playing || window.get_voice_mode() != VoiceMode::Idle {
        return;
    }
    let Some(clip) = usize::try_from(note)
        .ok()
        .and_then(|index: usize| voice.notes.borrow().get(index).cloned())
    else {
        return;
    };
    voice.conversing.hush();
    match Player::play(&clip) {
        Ok(player) => {
            voice.player.replace(Some(player));
            window.set_playing_note(note);
            let handle: Weak<AppWindow> = window.as_weak();
            let shared: Rc<Voice> = voice.clone();
            voice
                .playback
                .start(TimerMode::Repeated, REFRESH_INTERVAL, move || {
                    let finished: bool = shared
                        .player
                        .borrow()
                        .as_ref()
                        .is_none_or(Player::is_finished);
                    if finished && let Some(window) = handle.upgrade() {
                        stop_playback(&window, &shared);
                    }
                });
        }
        Err(message) => {
            window.set_error_text(format!("Could not play the voice note: {message}").into());
        }
    }
}

/// Silences the note that is playing, if any.
fn stop_playback(window: &AppWindow, voice: &Voice) {
    voice.playback.stop();
    voice.player.take();
    window.set_playing_note(-1);
}

/// Formats a duration as minutes and seconds.
fn clock(seconds: f32) -> String {
    let total: u32 = seconds.round() as u32;
    format!("{}:{:02}", total / 60, total % 60)
}
