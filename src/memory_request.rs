//! Recognizes a message that asks Koi to remember something, so that it is saved without
//! depending on the model calling a tool.

use koi::translation::variants;

/// Words that may come before the request itself.
const COURTESIES: &str = "hey |koi |please ";

/// Openings that ask to remember what follows them.
const REQUESTS: &str = "remember|always remember|don't forget|do not forget";

/// Parts of words that ask for a notification, which is a reminder and not a memory.
const NOTIFICATIONS: &str = "remind|notify";

/// Words after which a number tells when to do something.
const TIME_MARKERS: &str = " at | in ";

/// Word of an opening that asks to remember something for good.
const ALWAYS: &str = "always";

/// Starts of what follows an opening when it states something lasting, whatever times it
/// names.
const LASTING: &str = "that |always ";

/// Whether the message asks to save something in memory. Questions and requests to be
/// notified are left to the model.
pub fn asks_to_remember(message: &str) -> bool {
    let text: String = normalized(message);
    if text.ends_with(['?', '？'])
        || variants("Detection", NOTIFICATIONS)
            .iter()
            .any(|part: &&str| text.contains(part))
    {
        return false;
    }
    let request: &str = without_courtesies(&text);
    variants("Detection", REQUESTS)
        .iter()
        .any(|opening: &&str| {
            request
                .strip_prefix(opening)
                .and_then(|rest: &str| {
                    rest.strip_prefix(' ')
                        .or_else(|| written_without_spaces(opening).then_some(rest))
                })
                .is_some_and(|rest: &str| {
                    let lasting: bool = variants("Detection", ALWAYS)
                        .iter()
                        .any(|word: &&str| opening.contains(word))
                        || variants("Detection", LASTING)
                            .iter()
                            .any(|start: &&str| rest.starts_with(start));
                    lasting || !names_a_time(request)
                })
        })
}

/// Whether the words are in Japanese or Chinese, which put no spaces between them.
fn written_without_spaces(words: &str) -> bool {
    words.chars().any(|letter: char| letter >= '\u{3040}')
}

/// The message in lowercase, with single spaces and without commas, colons or the marks
/// that open a sentence in Spanish.
fn normalized(message: &str) -> String {
    message
        .to_lowercase()
        .replace([',', ':', '¡', '¿', '，', '：', '、'], " ")
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}

/// The text after any greeting or plea it starts with.
fn without_courtesies(mut text: &str) -> &str {
    while let Some(rest) = variants("Detection", COURTESIES)
        .iter()
        .find_map(|courtesy: &&str| text.strip_prefix(courtesy))
    {
        text = rest;
    }
    text
}

/// Whether the text says when something must happen.
fn names_a_time(text: &str) -> bool {
    variants("Detection", TIME_MARKERS)
        .iter()
        .any(|marker: &&str| {
            text.split(marker)
                .skip(1)
                .any(|rest: &str| rest.starts_with(|first: char| first.is_ascii_digit()))
        })
}
