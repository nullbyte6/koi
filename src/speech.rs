//! Spoken replies: cuts the streamed text into sentences and sends them to the voice server.

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

/// Port where the voice server listens on this computer.
pub(crate) const PORT: u16 = 18766;

/// Longest wait for the voice server to accept a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// Shortest sentence that is spoken on its own, in bytes.
const MIN_SENTENCE: usize = 12;

/// Marker that opens and closes a block of code, which is never read aloud.
const CODE_FENCE: &str = "```";

/// Handle to the voice server. Every call returns at once, and nothing is said
/// while the server is not running.
#[derive(Clone)]
pub struct Speaker {
    messages: Sender<Value>,
}

impl Speaker {
    /// Starts the thread that talks to the server.
    pub fn start() -> Self {
        let (messages, queued): (Sender<Value>, Receiver<Value>) = mpsc::channel();
        thread::spawn(move || deliver(queued));
        Self { messages }
    }

    /// Queues a sentence to be spoken.
    pub fn say(&self, text: String) {
        let _ = self.messages.send(json!({"type": "speak", "text": text}));
    }

    /// Silences whatever is being said.
    pub fn stop(&self) {
        let _ = self.messages.send(json!({"type": "stop"}));
    }
}

/// Writes each message to the server, reconnecting when the connection was lost.
fn deliver(queued: Receiver<Value>) {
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
        if let Some(stream) = connection.as_mut()
            && stream.write_all(line.as_bytes()).is_err()
        {
            connection = None;
        }
    }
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
