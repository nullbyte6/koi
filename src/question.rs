//! The questions that Koi asks with buttons to choose the answer from.

use ollama_rs::generation::tools::ToolInfo;
use serde_json::Value;

use crate::tools;

/// Name of the tool that asks.
pub const TOOL: &str = "ask_user";

/// Most answers offered for one question.
const MAX_OPTIONS: usize = 5;

/// A question and the answers offered for it.
pub struct Question {
    pub text: String,
    pub options: Vec<String>,
}

impl Question {
    /// Reads the arguments of the model. The options may come as a list or as one text with
    /// a line or a `|` between them.
    pub fn parse(arguments: &Value) -> Result<Self, String> {
        let text: &str = arguments
            .get("question")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text: &&str| !text.is_empty())
            .ok_or("missing string argument: question")?;
        let given: Vec<&str> = match arguments.get("options") {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
            Some(Value::String(joined)) => joined.split(['\n', '|']).collect(),
            _ => Vec::new(),
        };
        let options: Vec<String> = given
            .into_iter()
            .map(str::trim)
            .filter(|option: &&str| !option.is_empty())
            .take(MAX_OPTIONS)
            .map(str::to_string)
            .collect();
        if options.len() < 2 {
            return Err("offer at least two options".to_string());
        }
        Ok(Self {
            text: text.to_string(),
            options,
        })
    }
}

/// Definition sent to the model.
pub fn definition() -> ToolInfo {
    tools::definition(
        TOOL,
        "Show the user a question with two to five short options as buttons, and get the one \
         they press. This is the only way to offer options: call it at once, without saying \
         that you will ask and without writing the options in your reply. When the user \
         asks for options, make up good ones yourself. In options, put a | between one and \
         the next.",
        &[("question", "string"), ("options", "string")],
        &["question", "options"],
    )
}
