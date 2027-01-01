//! Recognizes a request that needs tools and a reply that claims to have used them, so that
//! the small model, which has none, does not answer as if it had done something.

use crate::calculation::unaccented;
use crate::translation::variants;

/// Parts of a message about something that only the tools can see or change, written
/// without accents.
const REQUESTS: &str =
    "task|reminder|routine|appointment|calendar| events|remind me|http://|https://|www.";

/// Parts of a reply that says something was done, or is about to be, written without
/// accents.
const CLAIMS: &str = "i've created|i created|i have created|i'll create|task created|\
    reminder created|i've saved|i saved|i've deleted|i deleted|i've scheduled|i've added|\
    i've opened|\
    i'll check|let me check|i'm going to check";

/// Parts of a message that asks for a saved account, in the languages of Koi, written in
/// lowercase and without the accents of vowels.
const SECRETS: [&str; 7] = [
    "password",
    "contraseña",
    "contrasena",
    "mot de passe",
    "usuario de",
    "パスワード",
    "密码",
];

/// What the model is told with a message that holds a link, since it tends to open it in the
/// browser when asked what it says, above all when "resume", the Spanish for summarize, is
/// read as the English word.
pub const LINK_NOTE: &str = "\n\n[To tell what a link says, call read_page. Call open only if \
    the user asks to open it. In Spanish, \"resume\" means summarize: it is not about \
    playing a video.]";

/// Whether the message holds the address of a web page.
pub fn holds_link(message: &str) -> bool {
    message.contains("http://") || message.contains("https://")
}

/// Whether the message asks for something that needs tools.
pub fn asks_for_action(message: &str) -> bool {
    holds_any(message, variants("Detection", REQUESTS)) || holds_any(message, SECRETS.to_vec())
}

/// Whether the reply says that it acted or will act.
pub fn claims_action(reply: &str) -> bool {
    holds_any(reply, variants("Detection", CLAIMS))
}

/// Whether the text holds any of the parts, however its accents and capitals are written.
fn holds_any(text: &str, parts: Vec<&str>) -> bool {
    let text: String = text.to_lowercase().chars().map(unaccented).collect();
    parts.iter().any(|part: &&str| text.contains(part))
}
