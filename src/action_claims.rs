//! Recognizes a request that needs tools and a reply that claims to have used them, so that
//! the small model, which has none, does not answer as if it had done something.

use crate::calculation::unaccented;
use crate::translation::variants;

/// Parts of a message about something that only the tools can see or change, written
/// without accents.
const REQUESTS: &str = "task|reminder|routine|remind me|http://|https://|www.";

/// Parts of a reply that says something was done, or is about to be, written without
/// accents.
const CLAIMS: &str = "i've created|i created|i have created|i'll create|task created|\
    reminder created|i've saved|i saved|i've deleted|i deleted|i've scheduled|i've added|\
    i've opened";

/// Whether the message asks for something that needs tools.
pub fn asks_for_action(message: &str) -> bool {
    holds_any(message, variants("Detection", REQUESTS))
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
