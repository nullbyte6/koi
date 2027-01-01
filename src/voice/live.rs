//! Live mode: a spoken conversation that goes on until it is closed. It listens, transcribes,
//! sends what was said as a message of the chat and speaks the reply, which the user can cut
//! short by speaking over it. With push to talk, the microphone is only open while a key is
//! held, which also cuts the reply short, and letting go of it ends the turn.

use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use koi::audio::{Clip, Recorder};
use koi::speech::Sentences;
use koi::transcribe::Transcriber;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use super::echo::EchoGate;
use super::{LOUD_LEVEL, MIN_SECONDS, Voice};
use crate::{AppWindow, EntryKind, LiveState, Preferences, VoiceMode, key_hook, push_entry};

/// Pause between looks at the microphone and at the reply.
const TICK: Duration = Duration::from_millis(50);

/// Loud looks from which a sound is taken to be speech rather than a knock or a click.
const SPEECH_TICKS: u32 = 3;

/// Quiet looks after which a lone noise is forgotten.
const NOISE_TICKS: u32 = 6;

/// Quiet looks after which the turn is transcribed ahead of its end.
const DRAFT_TICKS: u32 = 6;

/// Quiet looks that end a turn whose draft reads as a whole sentence.
const SHORT_PAUSE_TICKS: u32 = 11;

/// Quiet looks that end any turn.
const LONG_PAUSE_TICKS: u32 = 26;

/// Audio kept while Koi speaks, which holds the start of what cuts it short.
const CUT_IN_LEAD: f32 = 0.8;

/// Quiet looks after which a conversation opened by saying the name of Koi closes itself.
const CALLED_WAIT_TICKS: u32 = 160;

/// Shortest turn, in seconds, whose language is kept for the rest of the conversation.
const LANGUAGE_SECONDS: f32 = 2.0;

/// Longest turn of the user, in seconds.
const LONGEST: f32 = 30.0;

/// Audio kept from before the speech starts, so that its first sound is not lost.
const LEAD: f32 = 0.5;

/// Longest wait for the voice to make progress before listening again.
const VOICE_PATIENCE: Duration = Duration::from_secs(20);

/// What Whisper made of a turn of the user, with its language if it was heard well enough
/// to keep it.
#[derive(Clone)]
struct Transcription {
    text: Result<String, String>,
    language: Option<&'static str>,
}

impl Transcription {
    /// Whether the text reads as something finished, not as a turn cut in the middle.
    fn is_whole(&self) -> bool {
        self.text
            .as_ref()
            .is_ok_and(|text: &String| !text.ends_with("...") && text.ends_with(['.', '!', '?']))
    }
}

/// A transcription started during a pause, discarded if the user goes on.
struct Draft {
    receiver: Receiver<Transcription>,
    result: Option<Transcription>,
}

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
pub(super) struct Live {
    voice: Rc<Voice>,
    recorder: RefCell<Option<Recorder>>,
    turn: RefCell<Turn>,
    draft: RefCell<Option<Draft>>,
    echo: RefCell<EchoGate>,
    language: Cell<Option<&'static str>>,
    loud: Cell<u32>,
    quiet: Cell<u32>,
    called: Cell<bool>,
    push_to_talk: Cell<bool>,
    spent: Cell<bool>,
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
        self.voice.conversing.hush();
        window.set_error_text(SharedString::new());
        window.set_live_error(SharedString::new());
        self.language.set(None);
        self.called.set(false);
        self.push_to_talk
            .set(window.global::<Preferences>().get_push_to_talk());
        self.spent.set(false);
        self.listen(window);
        if window.get_live() == LiveState::Off {
            return;
        }
        if !self.push_to_talk.get() {
            self.echo.borrow_mut().open();
        }
        self.warm_up();
        let handle: Weak<AppWindow> = window.as_weak();
        let live: Rc<Self> = self.clone();
        self.timer.start(TimerMode::Repeated, TICK, move || {
            if let Some(window) = handle.upgrade() {
                live.tick(&window);
            }
        });
    }

    /// Opens the mode because the name of Koi was said, taking `request` as the first turn
    /// when the name came with one. A conversation opened like this closes itself once the
    /// user stays quiet.
    pub(super) fn call(self: &Rc<Self>, window: &AppWindow, request: Option<Clip>) {
        self.start(window);
        if window.get_live() == LiveState::Off {
            return;
        }
        self.called.set(true);
        if let Some(clip) = request {
            self.start_draft(clip);
            self.finish_turn(window);
        }
    }

    /// Loads the speech and reply models while the user says the first thing.
    fn warm_up(&self) {
        let transcriber: Arc<Transcriber> = self.voice.transcriber.clone();
        self.voice.conversing.runtime().spawn_blocking(move || {
            let _ = transcriber.warm_up();
        });
        self.voice.conversing.load_model();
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
        self.draft.take();
        self.echo.borrow_mut().close();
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

    /// Waits for the next turn of the user, with the microphone open unless a key has to be
    /// held to talk.
    fn listen(&self, window: &AppWindow) {
        self.forget_speech();
        window.set_live(LiveState::Listening);
        if !self.push_to_talk.get() {
            self.open_microphone(window);
        }
    }

    /// Opens the microphone, closing the mode if it cannot. Tells whether it is open.
    fn open_microphone(&self, window: &AppWindow) -> bool {
        match Recorder::start() {
            Ok(recorder) => {
                self.recorder.replace(Some(recorder));
                true
            }
            Err(message) => {
                self.end(window);
                window.set_error_text(format!("Could not listen: {message}").into());
                false
            }
        }
    }

    /// Forgets what had been heard of a turn of the user.
    fn forget_speech(&self) {
        self.draft.take();
        self.loud.set(0);
        self.quiet.set(0);
    }

    /// Closes the microphone while a reply is being worked out or said.
    fn stop_listening(&self, window: &AppWindow, state: LiveState) {
        self.recorder.take();
        window.set_live_hearing(false);
        window.set_live(state);
    }

    /// Advances whatever the current state is waiting for.
    fn tick(&self, window: &AppWindow) {
        if self.push_to_talk.get() {
            self.follow_key(window);
            if window.get_live() == LiveState::Off {
                return;
            }
        }
        if window.get_live() == LiveState::Listening {
            let answered: bool = self.turn.borrow().active && !is_asking(window);
            if answered {
                self.stop_listening(window, LiveState::Thinking);
            } else if !self.push_to_talk.get() {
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
        if window.get_live() == LiveState::Speaking {
            self.watch_for_cut_in(window);
        }
        self.follow(window);
    }

    /// Opens the microphone when the key to talk is pressed and sends what was said once it
    /// is let go, or once the turn is as long as it can be.
    fn follow_key(&self, window: &AppWindow) {
        let held: bool = key_hook::is_talk_key_held();
        if !held {
            self.spent.set(false);
        }
        let recorded: Option<(f32, f32)> = self
            .recorder
            .borrow()
            .as_ref()
            .map(|recorder: &Recorder| (recorder.level(), recorder.seconds()));
        match recorded {
            Some((level, seconds)) if held && seconds < LONGEST => {
                window.set_levels(ModelRc::new(VecModel::from(vec![level])));
            }
            Some(_) => {
                self.spent.set(held);
                self.release(window);
            }
            None if held && !self.spent.get() && self.can_talk(window) => self.press(window),
            None => self.wait_for_key(window),
        }
    }

    /// Whether pressing the key can start a turn: not while the last one is still being
    /// transcribed, nor while a card that cannot be answered by voice is waiting.
    fn can_talk(&self, window: &AppWindow) -> bool {
        self.turn.borrow().heard.is_none() && (is_asking(window) || !window.get_answering())
    }

    /// Cuts short whatever Koi is doing and listens for as long as the key is held.
    fn press(&self, window: &AppWindow) {
        self.cut_in(window);
        if self.open_microphone(window) {
            window.set_live_hearing(true);
        }
    }

    /// Closes the microphone and sends what was said while the key was held.
    fn release(&self, window: &AppWindow) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        window.set_live_hearing(false);
        self.forget_speech();
        self.start_draft(recorder.finish());
        self.finish_turn(window);
    }

    /// Closes a conversation opened by name when the key is left alone for too long.
    fn wait_for_key(&self, window: &AppWindow) {
        if self.called.get() && window.get_live() == LiveState::Listening {
            self.quiet.set(self.quiet.get() + 1);
            if self.quiet.get() >= CALLED_WAIT_TICKS {
                self.end(window);
            }
        }
    }

    /// Stops Koi as soon as the user speaks over its voice. While it works in silence, noise
    /// does not stop it.
    fn watch_for_cut_in(&self, window: &AppWindow) {
        let cut_in: bool = self
            .recorder
            .borrow()
            .as_ref()
            .is_some_and(|recorder: &Recorder| {
                recorder.keep_last(CUT_IN_LEAD);
                self.voice.conversing.speaker.is_playing()
                    && self
                        .echo
                        .borrow_mut()
                        .hears_user(recorder.level(), LOUD_LEVEL)
            });
        if cut_in {
            self.cut_in(window);
        }
    }

    /// Silences Koi and goes on with the turn that the user has started. A question that
    /// Koi was asking stays open, so that what is said answers it.
    fn cut_in(&self, window: &AppWindow) {
        self.voice.conversing.hush();
        if is_asking(window) {
            let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
            turn.sentences = Sentences::default();
            turn.queued = 0;
            turn.spoken = 0;
        } else {
            self.turn.take();
            if window.get_busy() {
                window.invoke_stop();
            }
        }
        self.forget_speech();
        self.loud.set(SPEECH_TICKS);
        window.set_live(LiveState::Listening);
    }

    /// Follows the microphone and ends the turn of the user after a pause, sooner if what
    /// was said reads as a whole sentence. What sounds while something else is speaking or
    /// replying is ignored.
    fn examine(&self, window: &AppWindow) {
        let mut abandoned: bool = false;
        let finished: bool = {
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
                self.loud.set(self.loud.get() + 1);
                self.quiet.set(0);
                self.draft.take();
            } else {
                self.quiet.set(self.quiet.get() + 1);
            }
            let speaking: bool = self.loud.get() >= SPEECH_TICKS;
            if deaf || (!speaking && self.quiet.get() >= NOISE_TICKS) {
                self.loud.set(0);
            }
            if deaf || !speaking {
                abandoned = self.called.get() && self.quiet.get() >= CALLED_WAIT_TICKS;
                recorder.keep_last(LEAD);
                false
            } else {
                if self.quiet.get() == DRAFT_TICKS {
                    self.start_draft(recorder.snapshot());
                }
                self.pause_is_over(recorder.seconds())
            }
        };
        if finished {
            self.finish_turn(window);
        } else if abandoned {
            self.end(window);
        }
    }

    /// Whether the user has been quiet long enough for the turn to be over.
    fn pause_is_over(&self, seconds: f32) -> bool {
        let mut draft: RefMut<'_, Option<Draft>> = self.draft.borrow_mut();
        if let Some(draft) = draft.as_mut()
            && draft.result.is_none()
        {
            draft.result = draft.receiver.try_recv().ok();
        }
        let whole: bool = draft
            .as_ref()
            .and_then(|draft: &Draft| draft.result.as_ref())
            .is_some_and(Transcription::is_whole);
        seconds >= LONGEST
            || self.quiet.get() >= LONG_PAUSE_TICKS
            || (whole && self.quiet.get() >= SHORT_PAUSE_TICKS)
    }

    /// Transcribes what has been said so far in the background.
    fn start_draft(&self, clip: Clip) {
        if clip.seconds() < MIN_SECONDS || clip.is_silent() {
            return;
        }
        let (sender, receiver): (Sender<Transcription>, Receiver<Transcription>) = mpsc::channel();
        let transcriber: Arc<Transcriber> = self.voice.transcriber.clone();
        let language: Option<&'static str> = self.language.get();
        self.voice.conversing.runtime().spawn_blocking(move || {
            let kept: bool = clip.seconds() >= LANGUAGE_SECONDS;
            let transcription: Transcription = match transcriber.transcribe_turn(&clip, language) {
                Ok((text, spoken)) => Transcription {
                    text: Ok(text),
                    language: spoken.filter(|_: &&str| kept),
                },
                Err(message) => Transcription {
                    text: Err(message),
                    language: None,
                },
            };
            let _ = sender.send(transcription);
        });
        self.draft.replace(Some(Draft {
            receiver,
            result: None,
        }));
    }

    /// Closes the microphone and sends the draft of the turn, or waits for it.
    fn finish_turn(&self, window: &AppWindow) {
        if self.draft.borrow().is_none() {
            let clip: Option<Clip> = self.recorder.borrow().as_ref().map(Recorder::drain);
            if let Some(clip) = clip {
                self.start_draft(clip);
            }
        }
        let Some(draft) = self.draft.take() else {
            self.forget_speech();
            return;
        };
        self.stop_listening(window, LiveState::Thinking);
        window.set_live_error(SharedString::new());
        match draft.result {
            Some(transcription) => {
                self.turn.take();
                self.send(window, transcription);
            }
            None => {
                self.turn.replace(Turn {
                    heard: Some(draft.receiver),
                    ..Turn::default()
                });
            }
        }
    }

    /// Writes what was heard in the chat and asks for the reply, or gives it as the answer
    /// to the question that Koi is waiting on.
    fn send(&self, window: &AppWindow, heard: Transcription) {
        if heard.language.is_some() {
            self.language.set(heard.language);
        }
        let text: String = match heard.text {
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
        if !self.push_to_talk.get() && self.recorder.borrow().is_none() {
            self.recorder.replace(Recorder::start().ok());
        }
        window.set_live_hearing(false);
        window.set_live(LiveState::Speaking);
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
/// it reads aloud. Returns the mode, so that it can be opened by voice.
pub(super) fn connect(window: &AppWindow, voice: Rc<Voice>) -> Rc<Live> {
    let live: Rc<Live> = Rc::new(Live {
        voice,
        recorder: RefCell::new(None),
        turn: RefCell::default(),
        draft: RefCell::new(None),
        echo: RefCell::default(),
        language: Cell::new(None),
        loud: Cell::new(0),
        quiet: Cell::new(0),
        called: Cell::new(false),
        push_to_talk: Cell::new(false),
        spent: Cell::new(false),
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
    let shared: Rc<Live> = live.clone();
    window.on_end_live(move || {
        if let Some(window) = handle.upgrade() {
            shared.end(&window);
        }
    });
    live
}
