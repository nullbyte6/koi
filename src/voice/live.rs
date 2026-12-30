//! Live mode: a spoken conversation that goes on until it is closed. It listens, transcribes,
//! sends what was said as a message of the chat and speaks the reply.

use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use koi::audio::{Clip, Recorder};
use koi::speech::Sentences;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use super::{LOUD_LEVEL, MIN_SECONDS, Voice, stop_playback};
use crate::{AppWindow, EntryKind, LiveState, VoiceMode, push_entry};

/// Pause between looks at the microphone and at the reply.
const TICK: Duration = Duration::from_millis(50);

/// Quiet looks that end a turn of the user.
const PAUSE_TICKS: u32 = 18;

/// Longest turn of the user, in seconds.
const LONGEST: f32 = 30.0;

/// Audio kept from before the speech starts, so that its first sound is not lost.
const LEAD: f32 = 0.5;

/// Longest wait for the voice to make progress before listening again.
const VOICE_PATIENCE: Duration = Duration::from_secs(20);

/// What Whisper made of a turn of the user.
type Transcription = Result<String, String>;

/// What the current turn has pending, dropped as a whole when the turn is left.
#[derive(Default)]
struct Turn {
    heard: Option<Receiver<Transcription>>,
    active: bool,
    sentences: Sentences,
    queued: usize,
    spoken: usize,
    progressed_at: Option<Instant>,
}

impl Turn {
    /// Notes that the turn moved on, so that the voice is given more time.
    fn progress(&mut self) {
        self.progressed_at = Some(Instant::now());
    }

    /// Whether nothing has moved on for too long.
    fn is_stuck(&self) -> bool {
        self.progressed_at
            .is_some_and(|since: Instant| since.elapsed() > VOICE_PATIENCE)
    }
}

/// The spoken conversation in progress.
struct Live {
    voice: Rc<Voice>,
    recorder: RefCell<Option<Recorder>>,
    turn: RefCell<Turn>,
    speaking: Cell<bool>,
    quiet: Cell<u32>,
    timer: Timer,
}

impl Live {
    /// Silences everything else and starts to listen.
    fn start(self: &Rc<Self>, window: &AppWindow) {
        if window.get_live() != LiveState::Off
            || window.get_busy()
            || window.get_voice_mode() != VoiceMode::Idle
        {
            return;
        }
        stop_playback(window, &self.voice);
        self.voice.conversing.hush();
        window.set_error_text(SharedString::new());
        window.set_live_error(SharedString::new());
        self.listen(window);
        if window.get_live() == LiveState::Off {
            return;
        }
        let handle: Weak<AppWindow> = window.as_weak();
        let live: Rc<Self> = self.clone();
        self.timer.start(TimerMode::Repeated, TICK, move || {
            if let Some(window) = handle.upgrade() {
                live.tick(&window);
            }
        });
    }

    /// Closes the live mode. A reply still arriving goes on being written, in silence.
    fn end(&self, window: &AppWindow) {
        if window.get_live() == LiveState::Off {
            return;
        }
        self.timer.stop();
        self.turn.take();
        self.voice.conversing.hush();
        self.recorder.take();
        window.set_live_hearing(false);
        window.set_live(LiveState::Off);
        window.set_live_error(SharedString::new());
        window.invoke_focus_prompt();
    }

    /// Cuts the reply short and listens again.
    fn interrupt(&self, window: &AppWindow) {
        if matches!(window.get_live(), LiveState::Thinking | LiveState::Speaking) {
            self.turn.take();
            if window.get_busy() {
                window.invoke_stop();
            }
            self.voice.conversing.hush();
            self.listen(window);
        }
    }

    /// Opens the microphone for the next turn of the user, closing the mode if it cannot.
    fn listen(&self, window: &AppWindow) {
        self.speaking.set(false);
        self.quiet.set(0);
        match Recorder::start() {
            Ok(recorder) => {
                self.recorder.replace(Some(recorder));
                window.set_live(LiveState::Listening);
            }
            Err(message) => {
                window.set_live(LiveState::Listening);
                self.end(window);
                window.set_error_text(format!("Could not listen: {message}").into());
            }
        }
    }

    /// Closes the microphone while a reply is being worked out or said.
    fn stop_listening(&self, window: &AppWindow, state: LiveState) {
        self.recorder.take();
        window.set_live_hearing(false);
        window.set_live(state);
    }

    /// Advances whatever the current state is waiting for.
    fn tick(&self, window: &AppWindow) {
        if window.get_live() == LiveState::Listening {
            let answered: bool = self.turn.borrow().active && !is_asking(window);
            if answered {
                self.stop_listening(window, LiveState::Thinking);
            } else {
                self.examine(window);
            }
            return;
        }
        let heard: Option<Transcription> = self
            .turn
            .borrow()
            .heard
            .as_ref()
            .and_then(|receiver: &Receiver<Transcription>| receiver.try_recv().ok());
        if let Some(heard) = heard {
            self.send(window, heard);
        }
        self.follow(window);
    }

    /// Follows the microphone and ends the turn of the user after a pause. What sounds while
    /// something else is speaking or replying is ignored.
    fn examine(&self, window: &AppWindow) {
        let clip: Option<Clip> = {
            let recorder: std::cell::Ref<'_, Option<Recorder>> = self.recorder.borrow();
            let Some(recorder) = recorder.as_ref() else {
                return;
            };
            let deaf: bool = self.voice.conversing.speaker.is_playing()
                || (window.get_busy() && !is_asking(window));
            let level: f32 = if deaf { 0.0 } else { recorder.level() };
            window.set_levels(ModelRc::new(VecModel::from(vec![level])));
            window.set_live_hearing(level > LOUD_LEVEL);
            if level > LOUD_LEVEL {
                self.speaking.set(true);
                self.quiet.set(0);
            } else {
                self.quiet.set(self.quiet.get() + 1);
            }
            if deaf || !self.speaking.get() {
                self.speaking.set(false);
                recorder.keep_last(LEAD);
                None
            } else if self.quiet.get() >= PAUSE_TICKS || recorder.seconds() >= LONGEST {
                Some(recorder.drain())
            } else {
                None
            }
        };
        if let Some(clip) = clip {
            self.transcribe(window, clip);
        }
    }

    /// Closes the microphone and works out what was said in the background.
    fn transcribe(&self, window: &AppWindow, clip: Clip) {
        if clip.seconds() < MIN_SECONDS || clip.is_silent() {
            self.speaking.set(false);
            return;
        }
        self.stop_listening(window, LiveState::Thinking);
        window.set_live_error(SharedString::new());
        let (sender, receiver): (Sender<Transcription>, Receiver<Transcription>) = mpsc::channel();
        let transcriber: std::sync::Arc<koi::transcribe::Transcriber> =
            self.voice.transcriber.clone();
        self.voice.conversing.runtime().spawn_blocking(move || {
            let _ = sender.send(transcriber.transcribe(&clip));
        });
        self.turn.replace(Turn {
            heard: Some(receiver),
            ..Turn::default()
        });
    }

    /// Writes what was heard in the chat and asks for the reply, or gives it as the answer
    /// to the question that Koi is waiting on.
    fn send(&self, window: &AppWindow, heard: Transcription) {
        let text: String = match heard {
            Ok(text) if !text.is_empty() => text,
            Ok(_) => return self.listen(window),
            Err(message) => return self.fail(window, format!("Could not transcribe: {message}")),
        };
        self.voice.conversing.speaker.stop();
        {
            let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
            turn.heard = None;
            turn.active = true;
            turn.progress();
        }
        if is_asking(window) {
            window.invoke_choose(text.into());
        } else {
            push_entry(window, EntryKind::User, text.as_str().into());
            let turn: u64 = self.voice.conversing.open_turn(window);
            self.voice.conversing.reply_to(window, &text, turn);
        }
    }

    /// Speaks each sentence of the reply as soon as it is complete.
    fn speak(&self, window: &AppWindow, chunk: &str) {
        let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
        if !turn.active || window.get_live() == LiveState::Off {
            return;
        }
        turn.progress();
        for sentence in turn.sentences.push(chunk) {
            self.say(window, &mut turn, sentence);
        }
    }

    /// Takes back what was being said of a reply that was dropped.
    fn discard(&self) {
        let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
        if turn.active {
            self.voice.conversing.speaker.stop();
            turn.sentences = Sentences::default();
            turn.queued = 0;
            turn.spoken = 0;
        }
    }

    /// Hands one sentence to the voice.
    fn say(&self, window: &AppWindow, turn: &mut Turn, sentence: String) {
        self.voice.conversing.speaker.say(sentence);
        turn.queued += 1;
        turn.progress();
        self.stop_listening(window, LiveState::Speaking);
    }

    /// Listens again once the reply has been heard, or once Koi has asked something.
    fn follow(&self, window: &AppWindow) {
        if window.get_live() == LiveState::Listening || !self.turn.borrow().active {
            return;
        }
        let asking: bool = is_asking(window);
        let ended: bool = !window.get_busy();
        let (heard, stuck): (bool, bool) = {
            let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
            if (ended || asking)
                && let Some(sentence) = turn.sentences.flush()
            {
                self.say(window, &mut turn, sentence);
            }
            let playing: bool = self.voice.conversing.speaker.is_playing();
            let spoken: usize = self.voice.conversing.speaker.spoken();
            if playing || spoken != turn.spoken {
                turn.spoken = spoken;
                turn.progress();
            }
            (!playing && spoken >= turn.queued, turn.is_stuck())
        };
        if ended && (heard || stuck) {
            self.turn.take();
            self.listen(window);
            if !window.get_error_text().is_empty() {
                window.set_live_error(window.get_error_text());
            } else if !heard {
                window.set_live_error("The voice did not answer".into());
            }
        } else if asking && heard {
            self.listen(window);
        }
    }

    /// Shows what went wrong and listens again.
    fn fail(&self, window: &AppWindow, message: String) {
        self.turn.take();
        self.listen(window);
        window.set_live_error(message.into());
    }
}

/// Whether Koi is waiting for the user to answer a question of the reply.
fn is_asking(window: &AppWindow) -> bool {
    window.get_busy() && window.get_question_options().row_count() > 0
}

/// Wires the button that opens the live mode, the controls of its view and the reply that
/// it reads aloud.
pub(super) fn connect(window: &AppWindow, voice: Rc<Voice>) {
    let live: Rc<Live> = Rc::new(Live {
        voice,
        recorder: RefCell::new(None),
        turn: RefCell::default(),
        speaking: Cell::new(false),
        quiet: Cell::new(0),
        timer: Timer::default(),
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Live> = live.clone();
    window.on_start_live(move || {
        if let Some(window) = handle.upgrade() {
            shared.start(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Live> = live.clone();
    window.on_interrupt_live(move || {
        if let Some(window) = handle.upgrade() {
            shared.interrupt(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Live> = live.clone();
    window.on_reply_chunk(move |chunk: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.speak(&window, &chunk);
        }
    });

    let shared: Rc<Live> = live.clone();
    window.on_reply_discarded(move || shared.discard());

    let handle: Weak<AppWindow> = window.as_weak();
    window.on_end_live(move || {
        if let Some(window) = handle.upgrade() {
            live.end(&window);
        }
    });
}
