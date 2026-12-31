//! What is kept of a chat so that it can be read and continued later.

use ollama_rs::generation::chat::ChatMessage;
use serde::{Deserialize, Serialize};

use crate::changes::FileChange;

/// Who a line of a chat comes from.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Author {
    User,
    Assistant,
    Tool,
    Reminder,
    Result,
}

/// One message as the window showed it.
#[derive(Serialize, Deserialize)]
pub struct Line {
    pub author: Author,
    pub text: String,
    #[serde(default)]
    pub rating: i32,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub elapsed: String,
    #[serde(default)]
    pub changes: Vec<FileChange>,
    #[serde(default)]
    pub pictures: Vec<String>,
    #[serde(default)]
    pub steps: Vec<String>,
}

/// A chat: what was shown, what the model was told and whether it read external content.
#[derive(Serialize, Deserialize)]
pub struct Transcript {
    pub lines: Vec<Line>,
    pub messages: Vec<ChatMessage>,
    pub tainted: bool,
    #[serde(default)]
    pub context_tokens: u64,
}
