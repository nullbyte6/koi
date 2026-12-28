//! Spoken replies: cuts the streamed text into sentences and has them spoken, either by
//! the voice server or by the LFM3-Omni model.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::audio::{Clip, Player};
use crate::lfm::Lfm;

/// Port where the voice server listens on this computer.
pub(crate) const PORT: u16 = 18766;

/// Longest wait for the voice server to accept a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// Shortest sentence that is spoken on its own, in bytes.
const MIN_SENTENCE: usize = 12;

/// Time during which a spoken mention of the name may still reach the microphone.
const ECHO: Duration = Duration::from_secs(20);

/// Marker that opens and closes a block of code, which is never read aloud.
const CODE_FENCE: &str = "```";

/// Sentences synthesized ahead of the one that is sounding.
const AHEAD: usize = 2;

/// Silence added after each sentence, in seconds, so that closing it cuts no sound.
const TAIL: f32 = 0.15;

/// Time without sentences after which the voice counts as quiet.
const QUIET: Duration = Duration::from_millis(500);

/// Pause between checks of the sentence that is sounding.
const PLAYBACK_CHECK: Duration = Duration::from_millis(20);

/// Which voice speaks and the factor applied to its samples.
#[derive(Clone)]
pub struct VoiceOutput {
    pub voice: String,
    pub level: f32,
    pub muted: bool,
}

/// Handle to the voice. Every call returns at once, and nothing is said while the
/// program that synthesizes it is not running.
#[derive(Clone)]
pub struct Speaker {
    messages: Sender<Value>,
    output: Arc<Mutex<VoiceOutput>>,
    named_at: Arc<Mutex<Option<Instant>>>,
    playing: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
}

impl Speaker {
    /// Starts the voice, spoken by `lfm` when given and by the voice server otherwise.
    pub fn start(output: VoiceOutput, lfm: Option<Arc<Lfm>>) -> Self {
        let (messages, queued): (Sender<Value>, Receiver<Value>) = mpsc::channel();
        let playing: Arc<AtomicBool> = Arc::default();
        let generation: Arc<AtomicU64> = Arc::default();
        let heard: Arc<AtomicBool> = playing.clone();
        match lfm {
            Some(lfm) => {
                let (clips, ready): (SyncSender<Sentence>, Receiver<Sentence>) =
                    mpsc::sync_channel(AHEAD);
                let current: Arc<AtomicU64> = generation.clone();
                thread::spawn(move || synthesize(queued, &lfm, &current, clips));
                let current: Arc<AtomicU64> = generation.clone();
                thread::spawn(move || play(ready, &current, &heard));
            }
            None => {
                thread::spawn(move || deliver(queued, heard));
            }
        }
        Self {
            messages,
            output: Arc::new(Mutex::new(output)),
            named_at: Arc::default(),
            playing,
            generation,
        }
    }

    /// Changes how the sentences queued from now on sound. Muting silences at once.
    pub fn set_output(&self, output: VoiceOutput) {
        let muted: bool = output.muted;
        *self.lock_output() = output;
        if muted {
            self.stop();
        }
    }

    /// Queues a sentence to be spoken.
    pub fn say(&self, text: String) {
        let output: VoiceOutput = self.lock_output().clone();
        if output.muted {
            return;
        }
        if text.to_lowercase().contains("koi")
            && let Ok(mut named_at) = self.named_at.lock()
        {
            *named_at = Some(Instant::now());
        }
        let _ = self.messages.send(json!({
            "type": "speak",
            "text": text,
            "voice": output.voice,
            "level": output.level,
            "generation": self.generation.load(Ordering::Relaxed),
        }));
    }

    /// Silences whatever is being said.
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.playing.store(false, Ordering::Relaxed);
        let _ = self.messages.send(json!({"type": "stop"}));
    }

    /// Whether the voice is sounding right now.
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    /// Whether Koi said its own name a moment ago, so hearing it is not a call.
    pub fn named_itself_recently(&self) -> bool {
        self.named_at
            .lock()
            .is_ok_and(|named_at: MutexGuard<'_, Option<Instant>>| {
                named_at.is_some_and(|moment: Instant| moment.elapsed() < ECHO)
            })
    }

    /// Locks the voice output, which stays usable even if another holder panicked.
    fn lock_output(&self) -> MutexGuard<'_, VoiceOutput> {
        self.output
            .lock()
            .unwrap_or_else(|poisoned: PoisonError<MutexGuard<'_, VoiceOutput>>| {
                poisoned.into_inner()
            })
    }
}

/// A synthesized sentence and the number of stops made before it was asked for.
type Sentence = (u64, Clip);

/// Turns each sentence that has not been stopped into audio.
fn synthesize(
    queued: Receiver<Value>,
    lfm: &Lfm,
    current: &AtomicU64,
    clips: SyncSender<Sentence>,
) {
    for message in queued {
        let generation: u64 = current.load(Ordering::Relaxed);
        if message["type"] != "speak" || message["generation"] != generation {
            continue;
        }
        let text: String = plain_text(message["text"].as_str().unwrap_or_default());
        let voice: &str = message["voice"].as_str().unwrap_or_default();
        let Ok(mut clip) = lfm.speak(&text, voice) else {
            continue;
        };
        let level: f32 = message["level"].as_f64().unwrap_or(1.0) as f32;
        for sample in &mut clip.samples {
            *sample = (*sample * level).clamp(-1.0, 1.0);
        }
        let tail: usize = (TAIL * clip.sample_rate as f32) as usize;
        clip.samples.resize(clip.samples.len() + tail, 0.0);
        if clips.send((generation, clip)).is_err() {
            return;
        }
    }
}

/// Plays the sentences in order, cutting the one that sounds when the voice is stopped.
fn play(ready: Receiver<Sentence>, current: &AtomicU64, playing: &AtomicBool) {
    loop {
        let (generation, clip): Sentence = match ready.recv_timeout(QUIET) {
            Ok(sentence) => sentence,
            Err(RecvTimeoutError::Timeout) => {
                playing.store(false, Ordering::Relaxed);
                match ready.recv() {
                    Ok(sentence) => sentence,
                    Err(_) => return,
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if generation != current.load(Ordering::Relaxed) {
            continue;
        }
        let Ok(player) = Player::play(&clip) else {
            continue;
        };
        playing.store(true, Ordering::Relaxed);
        while !player.is_finished() && generation == current.load(Ordering::Relaxed) {
            thread::sleep(PLAYBACK_CHECK);
        }
    }
}

/// The sentence without the addresses and the Markdown marks, which are not read aloud.
fn plain_text(sentence: &str) -> String {
    let words: Vec<&str> = sentence
        .split_whitespace()
        .map(|word: &str| word.split("](").next().unwrap_or(word))
        .filter(|word: &&str| !word.starts_with("http"))
        .collect();
    words
        .join(" ")
        .replace(['*', '_', '#', '`', '|', '[', ']', '>'], "")
}

/// Writes each message to the server, reconnecting when the connection was lost.
fn deliver(queued: Receiver<Value>, playing: Arc<AtomicBool>) {
    let address: SocketAddr = SocketAddr::from(([127, 0, 0, 1], PORT));
    let mut connection: Option<TcpStream> = None;
    for message in queued {
        let line: String = format!("{message}\n");
        let sent: bool = connection
            .as_mut()
            .is_some_and(|stream: &mut TcpStream| stream.write_all(line.as_bytes()).is_ok());
        if sent {
            continue;
        }
        connection = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).ok();
        if let Some(Ok(reading)) = connection.as_ref().map(TcpStream::try_clone) {
            let heard: Arc<AtomicBool> = playing.clone();
            thread::spawn(move || listen(reading, &heard));
        }
        if let Some(stream) = connection.as_mut()
            && stream.write_all(line.as_bytes()).is_err()
        {
            connection = None;
        }
    }
}

/// Notes what the server says about the voice until the connection closes.
fn listen(connection: TcpStream, playing: &AtomicBool) {
    for line in BufReader::new(connection).lines().map_while(Result::ok) {
        if let Ok(message) = serde_json::from_str::<Value>(&line)
            && message["type"] == "voice"
        {
            playing.store(message["playing"] == true, Ordering::Relaxed);
        }
    }
    playing.store(false, Ordering::Relaxed);
}

/// Collects a streamed reply and hands it out one sentence at a time.
#[derive(Default)]
pub struct Sentences {
    pending: String,
    in_code: bool,
    muted: bool,
}

impl Sentences {
    /// Adds a piece of the reply and returns the sentences it completed.
    pub fn push(&mut self, chunk: &str) -> Vec<String> {
        self.pending.push_str(chunk);
        let mut ready: Vec<String> = Vec::new();
        while let Some(end) = sentence_end(&self.pending) {
            let sentence: String = self.pending.drain(..end).collect();
            ready.extend(self.speakable(&sentence));
        }
        ready
    }

    /// Returns what is left once the reply pauses or ends.
    pub fn flush(&mut self) -> Option<String> {
        let rest: String = std::mem::take(&mut self.pending);
        self.speakable(&rest)
    }

    /// Forgets the unfinished sentence of a reply that will be written again.
    pub fn restart(&mut self) {
        self.pending.clear();
        self.in_code = false;
    }

    /// Discards the rest of the current reply.
    pub fn mute(&mut self) {
        self.muted = true;
    }

    /// Returns the sentence if it must be read aloud, keeping track of code blocks.
    fn speakable(&mut self, sentence: &str) -> Option<String> {
        let trimmed: &str = sentence.trim();
        if trimmed.starts_with(CODE_FENCE) {
            self.in_code = !self.in_code;
            return None;
        }
        let silent: bool =
            self.muted || self.in_code || !trimmed.chars().any(char::is_alphanumeric);
        (!silent).then(|| trimmed.to_string())
    }
}

/// Where the first complete sentence of `text` ends, if there is one.
///
/// Lines always end a sentence; punctuation does so only before a space and after
/// enough text, so that list numbers and abbreviations stay with what follows.
fn sentence_end(text: &str) -> Option<usize> {
    let mut previous: char = ' ';
    for (index, character) in text.char_indices() {
        let punctuated: bool = matches!(previous, '.' | '!' | '?' | '…' | ':')
            && character.is_whitespace()
            && index >= MIN_SENTENCE;
        if character == '\n' || punctuated {
            return Some(index + character.len_utf8());
        }
        previous = character;
    }
    None
}
