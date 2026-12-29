//! Spoken replies: cuts the streamed text into sentences, sends them to the voice server
//! and hears from it when the voice is sounding.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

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

/// Which voice speaks and the factor applied to its samples.
#[derive(Clone)]
pub struct VoiceOutput {
    pub voice: String,
    pub level: f32,
    pub muted: bool,
}

/// Handle to the voice server. Every call returns at once, and nothing is said
/// while the server is not running.
#[derive(Clone)]
pub struct Speaker {
    messages: Sender<Value>,
    output: Arc<Mutex<VoiceOutput>>,
    named_at: Arc<Mutex<Option<Instant>>>,
    playing: Arc<AtomicBool>,
}

impl Speaker {
    /// Starts the thread that talks to the server.
    pub fn start(output: VoiceOutput) -> Self {
        let (messages, queued): (Sender<Value>, Receiver<Value>) = mpsc::channel();
        let playing: Arc<AtomicBool> = Arc::default();
        let heard: Arc<AtomicBool> = playing.clone();
        thread::spawn(move || deliver(queued, heard));
        Self {
            messages,
            output: Arc::new(Mutex::new(output)),
            named_at: Arc::default(),
            playing,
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
        }));
    }

    /// Tells the server what the user said, so that the reply suits it.
    pub fn hear(&self, text: &str) {
        if self.lock_output().muted {
            return;
        }
        let _ = self.messages.send(json!({"type": "context", "text": text}));
    }

    /// Silences whatever is being said.
    pub fn stop(&self) {
        self.playing.store(false, Ordering::Relaxed);
        let _ = self.messages.send(json!({"type": "stop"}));
    }

    /// Whether the server says that the voice is sounding right now.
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
