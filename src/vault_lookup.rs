//! The tool that asks Koi to show a saved account. The model only names what it looks for:
//! the master password, the user names and the passwords never reach it.

use ollama_rs::generation::tools::ToolInfo;
use serde_json::Value;

use crate::tools;

/// Name of the tool that looks up an account.
pub const TOOL: &str = "find_password";

/// How a lookup ended.
pub enum Lookup {
    Shown(usize),
    NotFound,
    NoVault,
    Cancelled,
}

impl Lookup {
    /// What the model is told, which holds nothing of the vault.
    pub fn report(&self) -> String {
        match self {
            Self::Shown(count) => format!(
                "{count} matching account(s) are now on a card on the user's screen, with \
                 buttons to copy them. You cannot see them. Say so in one short sentence."
            ),
            Self::NotFound => "no saved account matches that name".to_string(),
            Self::NoVault => "there is no password vault yet: the user creates it in the Kura \
                              panel, opened from the prompt box"
                .to_string(),
            Self::Cancelled => "the user did not unlock the vault".to_string(),
        }
    }
}

/// The name of the site or application in the arguments of the model.
pub fn parse(arguments: &Value) -> Result<String, String> {
    arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name: &&str| !name.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "missing string argument: name".to_string())
}

/// Definition sent to the model.
pub fn definition() -> ToolInfo {
    tools::definition(
        TOOL,
        "Show the user their saved user name and password for a site or application. Call it \
         at once when they ask for either. Koi asks them for the master password in its own \
         window and shows the result there: you never see it. Never ask for a password in the \
         chat. Give as name only the site or application, such as GitHub.",
        &[("name", "string")],
        &["name"],
    )
}
