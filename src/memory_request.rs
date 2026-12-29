//! Recognizes a message that asks Koi to remember something, so that it is saved without
//! depending on the model calling a tool.

/// Words that may come before the request itself.
const COURTESIES: [&str; 5] = ["oye ", "hey ", "koi ", "por favor ", "please "];

/// Openings that ask to remember what follows them.
const REQUESTS: [&str; 14] = [
    "recuerda",
    "recuerde",
    "siempre recuerda",
    "quiero que recuerdes",
    "acuérdate",
    "acuerdate",
    "no olvides",
    "no te olvides",
    "guarda en tu memoria",
    "guarda en la memoria",
    "remember",
    "always remember",
    "don't forget",
    "do not forget",
];

/// Parts of words that ask for a notification, which is a reminder and not a memory.
const NOTIFICATIONS: [&str; 7] = [
    "avisa",
    "avísa",
    "recordar",
    "recuérdame",
    "recuerdame",
    "remind",
    "notify",
];

/// Words after which a number tells when to do something.
const TIME_MARKERS: [&str; 5] = [" a las ", " a la ", " en ", " at ", " in "];

/// Starts of what follows an opening when it states something lasting, whatever times it
/// names.
const LASTING: [&str; 4] = ["que ", "siempre ", "that ", "always "];

/// Whether the message asks to save something in memory. Questions and requests to be
/// notified are left to the model.
pub fn asks_to_remember(message: &str) -> bool {
    let text: String = normalized(message);
    if text.ends_with('?') || NOTIFICATIONS.iter().any(|part: &&str| text.contains(part)) {
        return false;
    }
    let request: &str = without_courtesies(&text);
    REQUESTS.iter().any(|opening: &&str| {
        request
            .strip_prefix(opening)
            .and_then(|rest: &str| rest.strip_prefix(' '))
            .is_some_and(|rest: &str| {
                let lasting: bool = opening.contains("always")
                    || opening.contains("siempre")
                    || LASTING.iter().any(|start: &&str| rest.starts_with(start));
                lasting || !names_a_time(request)
            })
    })
}

/// The message in lowercase, with single spaces and without commas, colons or the marks
/// that open a sentence in Spanish.
fn normalized(message: &str) -> String {
    message
        .to_lowercase()
        .replace([',', ':', '¡', '¿'], " ")
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}

/// The text after any greeting or plea it starts with.
fn without_courtesies(mut text: &str) -> &str {
    while let Some(rest) = COURTESIES
        .iter()
        .find_map(|courtesy: &&str| text.strip_prefix(courtesy))
    {
        text = rest;
    }
    text
}

/// Whether the text says when something must happen.
fn names_a_time(text: &str) -> bool {
    TIME_MARKERS.iter().any(|marker: &&str| {
        text.split(marker)
            .skip(1)
            .any(|rest: &str| rest.starts_with(|first: char| first.is_ascii_digit()))
    })
}
