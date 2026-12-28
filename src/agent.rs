//! Agent loop: asks the model, applies the permission rules and runs its tools.

use std::sync::atomic::{AtomicBool, Ordering};

use ollama_rs::Ollama;
use ollama_rs::error::Result as OllamaResult;
use ollama_rs::generation::chat::request::ChatMessageRequest;
use ollama_rs::generation::chat::{ChatMessage, ChatMessageResponse, ChatMessageResponseStream};
use ollama_rs::generation::tools::ToolCall;
use ollama_rs::models::ModelOptions;
use tokio::sync::oneshot;
use tokio_stream::StreamExt;

use crate::audit::AuditLog;
use crate::chat::{ConfirmationRequest, ReplyEvent};
use crate::permissions::{Verdict, evaluate};
use crate::server::OllamaServer;
use crate::tools::{self, Action, Environment};

/// Model used for general conversation.
pub const MODEL_NAME: &str = "qwen3.5:4b";

/// Context window requested from Ollama, in tokens.
pub const CONTEXT_TOKENS: u64 = 32_768;

/// Most model requests allowed within one turn.
const MAX_STEPS: usize = 8;

/// What the model is told when it titles a chat.
const TITLE_INSTRUCTIONS: &str = "Write a title of at most five words that summarizes the \
    user's message, in the language of the message. Do not answer the message. \
    Reply with the title only, without quotes or a final period.";

/// Runs turns and remembers whether the session has read external content.
pub struct Agent {
    environment: Environment,
    audit: AuditLog,
    server: OllamaServer,
    tainted: AtomicBool,
}

impl Agent {
    /// Creates an agent limited to the folders of `environment`.
    pub fn new(environment: Environment, audit: AuditLog) -> Self {
        Self {
            environment,
            audit,
            server: OllamaServer::default(),
            tainted: AtomicBool::new(false),
        }
    }

    /// Starts the model server if it is not running yet.
    pub async fn start_server(&self) -> Result<(), String> {
        self.server.ensure_running().await
    }

    /// Whether the chat in progress has read external content.
    pub fn is_tainted(&self) -> bool {
        self.tainted.load(Ordering::Relaxed)
    }

    /// Sets whether the chat now in progress has read external content.
    pub fn set_tainted(&self, tainted: bool) {
        self.tainted.store(tainted, Ordering::Relaxed);
    }

    /// Asks the model for a short title that summarizes the first message of a chat.
    pub async fn title(&self, message: &str) -> Result<String, String> {
        self.start_server().await?;
        let messages: Vec<ChatMessage> = vec![
            ChatMessage::system(TITLE_INSTRUCTIONS.to_string()),
            ChatMessage::user(message.to_string()),
        ];
        let request: ChatMessageRequest = ChatMessageRequest::new(MODEL_NAME.to_string(), messages)
            .options(ModelOptions::default().num_ctx(CONTEXT_TOKENS))
            .think(false);
        let response: ChatMessageResponse = Ollama::default()
            .send_chat_messages(request)
            .await
            .map_err(|error: ollama_rs::error::OllamaError| error.to_string())?;
        Ok(response.message.content)
    }

    /// Erases the record of every tool call.
    pub fn erase_audit_log(&self) -> Result<(), String> {
        self.audit
            .erase()
            .map_err(|error: rusqlite::Error| error.to_string())
    }

    /// Answers the conversation, reporting progress through `on_event`.
    pub async fn reply(&self, messages: Vec<ChatMessage>, on_event: impl Fn(ReplyEvent)) {
        match self.run_steps(messages, &on_event).await {
            Ok(()) => on_event(ReplyEvent::Finished),
            Err(message) => on_event(ReplyEvent::Failed(message)),
        }
    }

    /// Alternates model requests and tool calls until the model stops calling tools.
    async fn run_steps(
        &self,
        mut messages: Vec<ChatMessage>,
        on_event: &impl Fn(ReplyEvent),
    ) -> Result<(), String> {
        self.start_server().await?;
        for _ in 0..MAX_STEPS {
            let answer: ChatMessage = request_answer(messages.clone(), on_event).await?;
            if answer.tool_calls.is_empty() {
                return Ok(());
            }
            let calls: Vec<ToolCall> = answer.tool_calls.clone();
            let mut step: Vec<ChatMessage> = vec![answer];
            for call in calls {
                let result: String = self.run_tool(&call, on_event).await;
                let mut message: ChatMessage =
                    ChatMessage::tool(result).with_tool_name(call.function.name);
                message.tool_call_id = call.id;
                step.push(message);
            }
            messages.extend(step.iter().cloned());
            on_event(ReplyEvent::Step(step));
        }
        Err("this turn reached the maximum number of steps".to_string())
    }

    /// Validates, authorizes, records and runs one call, returning the text for the model.
    async fn run_tool(&self, call: &ToolCall, on_event: &impl Fn(ReplyEvent)) -> String {
        let name: &str = &call.function.name;
        let arguments: String = call.function.arguments.to_string();
        let parsed: Result<Action, String> =
            Action::parse(name, &call.function.arguments, &self.environment);
        let action: Action = match parsed {
            Ok(action) => action,
            Err(error) => {
                on_event(ReplyEvent::Activity(format!("{name} rejected: {error}")));
                let _ = self.audit.record(name, &arguments, "invalid");
                return format!("error: {error}");
            }
        };

        let decision: &str = self.authorize(&action, on_event).await;
        let entry: i64 = match self.audit.record(name, &arguments, decision) {
            Ok(entry) => entry,
            Err(error) => return format!("error: not run, the audit log failed: {error}"),
        };
        if decision == "denied" {
            return "error: the user denied this call".to_string();
        }

        on_event(ReplyEvent::Activity(action.describe(&self.environment)));
        let result: String = match action.execute(&self.environment).await {
            Ok(output) => output,
            Err(error) => format!("error: {error}"),
        };
        if action.brings_external_content() {
            self.tainted.store(true, Ordering::Relaxed);
        }
        if let Err(error) = self.audit.finish(entry, &result) {
            on_event(ReplyEvent::Activity(format!(
                "Could not update the audit log: {error}"
            )));
        }
        result
    }

    /// Applies the permission rules, asking the user when they require it.
    async fn authorize(&self, action: &Action, on_event: &impl Fn(ReplyEvent)) -> &'static str {
        let tainted: bool = self.tainted.load(Ordering::Relaxed);
        if matches!(evaluate(action.risk(), tainted), Verdict::Allow) {
            return "allowed";
        }
        let (answer, approval): (oneshot::Sender<bool>, oneshot::Receiver<bool>) =
            oneshot::channel();
        on_event(ReplyEvent::Confirm(ConfirmationRequest {
            description: action.describe(&self.environment),
            answer,
        }));
        if approval.await.unwrap_or(false) {
            "approved"
        } else {
            "denied"
        }
    }
}

/// Sends one request and collects the streamed answer, including its tool calls.
async fn request_answer(
    messages: Vec<ChatMessage>,
    on_event: &impl Fn(ReplyEvent),
) -> Result<ChatMessage, String> {
    let options: ModelOptions = ModelOptions::default().num_ctx(CONTEXT_TOKENS);
    let request: ChatMessageRequest = ChatMessageRequest::new(MODEL_NAME.to_string(), messages)
        .options(options)
        .tools(tools::definitions())
        .think(false);

    let response: OllamaResult<ChatMessageResponseStream> =
        Ollama::default().send_chat_messages_stream(request).await;
    let mut stream: ChatMessageResponseStream =
        response.map_err(|error: ollama_rs::error::OllamaError| error.to_string())?;
    let mut answer: ChatMessage = ChatMessage::assistant(String::new());

    while let Some(item) = stream.next().await {
        let part: ChatMessageResponse =
            item.map_err(|error: ollama_rs::error::OllamaError| error.to_string())?;
        answer.tool_calls.extend(part.message.tool_calls);
        if !part.message.content.is_empty() {
            answer.content.push_str(&part.message.content);
            on_event(ReplyEvent::Chunk(part.message.content));
        }
    }
    Ok(answer)
}
