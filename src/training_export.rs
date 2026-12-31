//! Writes the saved chats as examples to train the conversation model with: what it is told
//! and what it should answer, one example to a line of JSON.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use koi::agent::{self, HAND_OVER_TOOL};
use koi::store::{ChatSummary, Store};
use koi::transcript::{Author, Line, Transcript};
use ollama_rs::generation::chat::ChatMessage;
use serde_json::{Value, json};

/// Step that a saved chat shows when the conversation model handed a request over.
const HAND_OVER_STEP: &str = "Switched to agent mode";

/// A message of the user and what came of it.
#[derive(Default)]
struct Turn {
    prompt: String,
    reply: String,
    rating: i32,
    handed_over: bool,
    used_tools: bool,
}

/// Writes the examples of every saved chat to a new file in `folder` and says how many
/// there are. `instructions` is the system message that the model gets now.
pub fn export(store: &Store, folder: &Path, instructions: &str) -> Result<String, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let disk = |error: std::io::Error| -> String { error.to_string() };
    let chats: Vec<ChatSummary> = store.chats().map_err(database)?;
    let mut examples: Vec<String> = Vec::new();
    for chat in chats {
        let content: Option<String> = store.chat(chat.id).map_err(database)?;
        let transcript: Option<Transcript> =
            content.and_then(|content: String| serde_json::from_str(&content).ok());
        if let Some(transcript) = transcript {
            examples.extend(chat_examples(&transcript.lines, instructions));
        }
    }
    let seconds: u64 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since: std::time::Duration| since.as_secs());
    fs::create_dir_all(folder).map_err(disk)?;
    let file: PathBuf = folder.join(format!("conversation-{seconds}.jsonl"));
    fs::write(&file, examples.join("\n")).map_err(disk)?;
    Ok(format!(
        "Exported {} training examples to {}",
        examples.len(),
        file.display()
    ))
}

/// The messages of a chat grouped by what the user asked.
fn turns(lines: &[Line]) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    for line in lines {
        if line.author == Author::User {
            turns.push(Turn {
                prompt: line.text.clone(),
                ..Turn::default()
            });
            continue;
        }
        let Some(turn) = turns.last_mut() else {
            continue;
        };
        match line.author {
            Author::Assistant => {
                if !turn.reply.is_empty() {
                    turn.reply.push_str("\n\n");
                }
                turn.reply.push_str(&line.text);
                if line.rating != 0 {
                    turn.rating = line.rating;
                }
            }
            Author::Tool => {
                turn.used_tools = true;
                turn.handed_over |= line.text == HAND_OVER_STEP
                    || line
                        .steps
                        .iter()
                        .any(|step: &String| step == HAND_OVER_STEP);
            }
            _ => {}
        }
    }
    turns
}

/// One example for each turn that the conversation model answered or handed over. Turns
/// that used tools without it, as in the agent mode, are left out.
fn chat_examples(lines: &[Line], instructions: &str) -> Vec<String> {
    let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": instructions })];
    let mut examples: Vec<String> = Vec::new();
    for turn in turns(lines) {
        messages.push(json!({ "role": "user", "content": turn.prompt }));
        let answer: Option<Value> = if turn.handed_over {
            Some(json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "type": "function",
                    "function": { "name": HAND_OVER_TOOL, "arguments": {} },
                }],
            }))
        } else if !turn.used_tools && !turn.reply.is_empty() {
            Some(json!({ "role": "assistant", "content": turn.reply }))
        } else {
            None
        };
        if let Some(answer) = answer {
            let mut shown: Vec<Value> = messages.clone();
            shown.push(answer);
            let tools: Vec<ollama_rs::generation::tools::ToolInfo> = agent::router_tools();
            examples.push(
                json!({ "rating": turn.rating, "messages": shown, "tools": tools }).to_string(),
            );
        }
        if !turn.reply.is_empty() {
            messages.push(json!(ChatMessage::assistant(turn.reply)));
        }
    }
    examples
}
