//! Live mode: a spoken conversation that goes on until it is closed. It listens, transcribes,
//! asks the conversation model and speaks the reply, without writing anything in the chat.

use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use koi::audio::{Clip, Recorder};
use koi::chat::{Conversation, ReplyEvent};
use koi::speech::Sentences;
use koi::style::Mode;
use ollama_rs::generation::chat::ChatMessage;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use tokio::task::JoinHandle;

use super::{LOUD_LEVEL, MIN_SECONDS, Voice, stop_playback};
use crate::{AppWindow, LiveState, VoiceMode, lock};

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

/// What arrives from the work done in the background during a turn.
enum Signal {
    Heard(Result<String, String>),
    Reply(ReplyEvent),
}

/// What one turn has pending, dropped as a whole when the turn is left.
struct Turn {
    signals: Receiver<Signal>,
    sender: Sender<Signal>,
    task: Option<JoinHandle<()>>,
    sentences: Sentences,
    queued: usize,
    replied: bool,
    spoken: usize,
    progressed_at: Instant,
}

impl Turn {
    /// A turn with nothing done yet.
    fn new() -> Self {
        let (sender, signals): (Sender<Signal>, Receiver<Signal>) = mpsc::channel();
        Self {
            signals,
            sender,
            task: None,
            sentences: Sentences::default(),
            queued: 0,
            replied: false,
            spoken: 0,
            progressed_at: Instant::now(),
        }
    }
}

/// The spoken conversation in progress.
struct Live {
    voice: Rc<Voice>,
    conversation: RefCell<Option<Conversation>>,
    recorder: RefCell<Option<Recorder>>,
    turn: RefCell<Turn>,
    speaking: Cell<bool>,
    quiet: Cell<u32>,
    timer: Timer,
}

impl Live {
    /// Silences everything else and starts to listen, knowing what the chat on screen says.
    fn start(self: &Rc<Self>, window: &AppWindow) {
        if window.get_live() != LiveState::Off
            || window.get_busy()
            || window.get_voice_mode() != VoiceMode::Idle
        {
            return;
        }
        stop_playback(window, &self.voice);
        self.voice.conversing.hush();
        let aside: Conversation = lock(&self.voice.conversing.session).conversation.aside();
        self.conversation.replace(Some(aside));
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

    /// Closes the live mode and forgets what was said in it.
    fn end(&self, window: &AppWindow) {
        if window.get_live() == LiveState::Off {
            return;
        }
        self.timer.stop();
        self.leave_turn();
        self.recorder.take();
        self.conversation.take();
        window.set_live_hearing(false);
        window.set_live(LiveState::Off);
        window.set_live_error(SharedString::new());
        window.invoke_focus_prompt();
    }

    /// Cuts the reply short and listens again.
    fn interrupt(&self, window: &AppWindow) {
        if matches!(window.get_live(), LiveState::Thinking | LiveState::Speaking) {
            self.leave_turn();
            self.listen(window);
        }
    }

    /// Stops the work and the voice of the current turn.
    fn leave_turn(&self) {
        let left: Turn = self.turn.replace(Turn::new());
        if let Some(task) = left.task {
            task.abort();
        }
        self.voice.conversing.speaker.stop();
        if let Some(conversation) = self.conversation.borrow_mut().as_mut() {
            conversation.end_turn();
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

    /// Advances whatever the current state is waiting for.
    fn tick(&self, window: &AppWindow) {
        if window.get_live() == LiveState::Listening {
            self.examine(window);
            return;
        }
        loop {
            let signal: Result<Signal, mpsc::TryRecvError> = self.turn.borrow().signals.try_recv();
            match signal {
                Ok(Signal::Heard(heard)) => self.ask(window, heard),
                Ok(Signal::Reply(event)) => self.take(window, event),
                Err(_) => break,
            }
        }
        self.wait_for_voice(window);
    }

    /// Follows the microphone and ends the turn of the user after a pause.
    fn examine(&self, window: &AppWindow) {
        let clip: Option<Clip> = {
            let recorder: std::cell::Ref<'_, Option<Recorder>> = self.recorder.borrow();
            let Some(recorder) = recorder.as_ref() else {
                return;
            };
            let level: f32 = recorder.level();
            window.set_levels(ModelRc::new(VecModel::from(vec![level])));
            window.set_live_hearing(level > LOUD_LEVEL);
            if level > LOUD_LEVEL {
                self.speaking.set(true);
                self.quiet.set(0);
            } else {
                self.quiet.set(self.quiet.get() + 1);
            }
            if !self.speaking.get() {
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
        self.recorder.take();
        window.set_live_hearing(false);
        window.set_live(LiveState::Thinking);
        window.set_live_error(SharedString::new());
        let turn: Turn = Turn::new();
        let sender: Sender<Signal> = turn.sender.clone();
        let transcriber: std::sync::Arc<koi::transcribe::Transcriber> =
            self.voice.transcriber.clone();
        self.voice.conversing.runtime().spawn_blocking(move || {
            let _ = sender.send(Signal::Heard(transcriber.transcribe(&clip)));
        });
        self.turn.replace(turn);
    }

    /// Sends what was heard to the conversation model.
    fn ask(&self, window: &AppWindow, heard: Result<String, String>) {
        let text: String = match heard {
            Ok(text) if !text.is_empty() => text,
            Ok(_) => return self.listen(window),
            Err(message) => return self.fail(window, format!("Could not transcribe: {message}")),
        };
        let now: String = self
            .voice
            .conversing
            .store
            .now_description()
            .unwrap_or_else(|error: rusqlite::Error| format!("unknown ({error})"));
        let Some(messages) =
            self.conversation
                .borrow_mut()
                .as_mut()
                .map(|conversation: &mut Conversation| {
                    conversation.begin_turn(&text, &now, false, Vec::new())
                })
        else {
            return;
        };
        self.voice.conversing.speaker.stop();
        self.voice.conversing.speaker.hear(&text);
        let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
        turn.progressed_at = Instant::now();
        turn.task = Some(self.request(messages, turn.sender.clone()));
    }

    /// Asks for the reply in the background, without tools.
    fn request(&self, messages: Vec<ChatMessage>, sender: Sender<Signal>) -> JoinHandle<()> {
        let agent: std::sync::Arc<koi::agent::Agent> = self.voice.conversing.agent.clone();
        self.voice.conversing.runtime().spawn(async move {
            agent
                .reply(
                    messages,
                    Mode::Conversation,
                    false,
                    move |event: ReplyEvent| {
                        let _ = sender.send(Signal::Reply(event));
                    },
                )
                .await;
        })
    }

    /// Speaks each sentence of the reply as soon as it is complete.
    fn take(&self, window: &AppWindow, event: ReplyEvent) {
        match event {
            ReplyEvent::Chunk(chunk) => {
                if let Some(conversation) = self.conversation.borrow_mut().as_mut() {
                    conversation.append_reply(&chunk);
                }
                let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
                for sentence in turn.sentences.push(&chunk) {
                    self.say(window, &mut turn, sentence);
                }
            }
            ReplyEvent::Finished => {
                if let Some(conversation) = self.conversation.borrow_mut().as_mut() {
                    conversation.end_turn();
                }
                let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
                if let Some(sentence) = turn.sentences.flush() {
                    self.say(window, &mut turn, sentence);
                }
                turn.replied = true;
                turn.progressed_at = Instant::now();
            }
            ReplyEvent::Failed(message) => {
                self.fail(window, format!("Could not complete the reply: {message}"));
            }
            _ => {}
        }
    }

    /// Hands one sentence to the voice.
    fn say(&self, window: &AppWindow, turn: &mut Turn, sentence: String) {
        self.voice.conversing.speaker.say(sentence);
        turn.queued += 1;
        turn.progressed_at = Instant::now();
        window.set_live(LiveState::Speaking);
    }

    /// Listens again once the whole reply has been heard, or if the voice gives no sign.
    fn wait_for_voice(&self, window: &AppWindow) {
        if window.get_live() == LiveState::Listening {
            return;
        }
        let finished: bool = {
            let mut turn: RefMut<'_, Turn> = self.turn.borrow_mut();
            let playing: bool = self.voice.conversing.speaker.is_playing();
            let spoken: usize = self.voice.conversing.speaker.spoken();
            if playing || spoken != turn.spoken {
                turn.spoken = spoken;
                turn.progressed_at = Instant::now();
            }
            let heard: bool = !playing && spoken >= turn.queued;
            turn.replied && (heard || turn.progressed_at.elapsed() > VOICE_PATIENCE)
        };
        if finished {
            let silent: bool = self.turn.borrow().spoken < self.turn.borrow().queued;
            self.turn.replace(Turn::new());
            self.listen(window);
            if silent {
                window.set_live_error("The voice did not answer".into());
            }
        }
    }

    /// Shows what went wrong and listens again.
    fn fail(&self, window: &AppWindow, message: String) {
        self.leave_turn();
        self.listen(window);
        window.set_live_error(message.into());
    }
}

/// Wires the button that opens the live mode and the controls of its view.
pub(super) fn connect(window: &AppWindow, voice: Rc<Voice>) {
    let live: Rc<Live> = Rc::new(Live {
        voice,
        conversation: RefCell::new(None),
        recorder: RefCell::new(None),
        turn: RefCell::new(Turn::new()),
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
    window.on_end_live(move || {
        if let Some(window) = handle.upgrade() {
            live.end(&window);
        }
    });
}
