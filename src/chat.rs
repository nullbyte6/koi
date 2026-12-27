//! Conversation history and streamed replies from a local Ollama model.

use ollama_rs::Ollama;
use ollama_rs::error::Result as OllamaResult;
use ollama_rs::generation::chat::request::ChatMessageRequest;
use ollama_rs::generation::chat::{ChatMessage, ChatMessageResponse, ChatMessageResponseStream};
use ollama_rs::models::ModelOptions;
use tokio_stream::StreamExt;

/// Model used for general conversation.
const MODEL_NAME: &str = "qwen3.5:4b";

/// Context window requested from Ollama, in tokens.
const CONTEXT_TOKENS: u64 = 32_768;

/// Fixed instructions placed first so that Ollama can reuse its prompt cache.
const SYSTEM_PROMPT: &str = "Eres Rumbo, un asistente de escritorio. \
    Responde de forma clara y breve, en el idioma del usuario.";

/// Progress of a reply that is being generated.
pub enum ReplyEvent {
    Chunk(String),
    Finished,
    Failed(String),
}

/// Messages exchanged so far, including the turn in progress.
pub struct Conversation {
    history: Vec<ChatMessage>,
    pending_reply: String,
}

impl Conversation {
    /// Creates a conversation that only holds the system instructions.
    pub fn new() -> Self {
        let system_message: ChatMessage = ChatMessage::system(SYSTEM_PROMPT.to_string());
        Self {
            history: vec![system_message],
            pending_reply: String::new(),
        }
    }

    /// Adds the user prompt and returns the messages to send to the model.
    pub fn begin_turn(&mut self, prompt: &str) -> Vec<ChatMessage> {
        self.history.push(ChatMessage::user(prompt.to_string()));
        self.history.clone()
    }

    /// Accumulates a fragment of the reply in progress.
    pub fn append_reply(&mut self, chunk: &str) {
        self.pending_reply.push_str(chunk);
    }

    /// Stores the reply, or forgets the prompt if the model did not answer it.
    pub fn end_turn(&mut self) {
        let reply: String = std::mem::take(&mut self.pending_reply);
        if reply.is_empty() {
            self.history.pop();
        } else {
            self.history.push(ChatMessage::assistant(reply));
        }
    }
}

impl Default for Conversation {
    /// Same as [`Conversation::new`].
    fn default() -> Self {
        Self::new()
    }
}

/// Requests a reply and reports it through `on_event` as it arrives.
pub async fn stream_reply(messages: Vec<ChatMessage>, on_event: impl Fn(ReplyEvent)) {
    let options: ModelOptions = ModelOptions::default().num_ctx(CONTEXT_TOKENS);
    let request: ChatMessageRequest = ChatMessageRequest::new(MODEL_NAME.to_string(), messages)
        .options(options)
        .think(false);

    let response: OllamaResult<ChatMessageResponseStream> =
        Ollama::default().send_chat_messages_stream(request).await;
    let mut stream: ChatMessageResponseStream = match response {
        Ok(stream) => stream,
        Err(error) => return on_event(ReplyEvent::Failed(error.to_string())),
    };

    while let Some(item) = stream.next().await {
        let part: ChatMessageResponse = match item {
            Ok(part) => part,
            Err(error) => return on_event(ReplyEvent::Failed(error.to_string())),
        };
        if !part.message.content.is_empty() {
            on_event(ReplyEvent::Chunk(part.message.content));
        }
    }
    on_event(ReplyEvent::Finished);
}
