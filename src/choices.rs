//! Recognizes a request for options and the options that a reply writes out, so that they
//! can be offered as buttons without depending on the model calling its tool.

/// Parts of a message that ask to be offered something to choose from.
const REQUESTS: [&str; 11] = [
    "pregúntame",
    "preguntame",
    "ofréceme",
    "ofreceme",
    "dame opciones",
    "dame algunas opciones",
    "con opciones",
    "opciones para elegir",
    "ask me",
    "give me options",
    "give me some options",
];

/// Words of a question that asks to choose.
const CHOOSING: [&str; 9] = [
    "cuál",
    "cual",
    "prefieres",
    "elige",
    "apetece",
    "which",
    "prefer",
    "pick",
    "choose",
];

/// Fewest and most options that get buttons.
const OPTIONS: std::ops::RangeInclusive<usize> = 2..=5;

/// Longest option that fits a button, in characters.
const OPTION_CHARS: usize = 60;

/// Note that goes with a request for options to the model.
pub const NOTE: &str = "\n\n[The user wants to choose with buttons. Unless ask_user already \
    returned their choice, call ask_user now, without writing any text.]";

/// Whether the message asks Koi for options to choose from.
pub fn asks_for_options(message: &str) -> bool {
    let text: String = message.to_lowercase();
    REQUESTS.iter().any(|request: &&str| text.contains(request))
}

/// The options that a reply writes out, as a list or between `|`, when there is something
/// to choose: the user `asked` for options, or a question of the reply asks to pick one.
pub fn written_in(reply: &str, asked: bool) -> Vec<String> {
    let choosing: bool = reply.lines().any(|line: &str| {
        let line: String = line.to_lowercase();
        line.contains('?') && CHOOSING.iter().any(|word: &&str| line.contains(word))
    });
    if !asked && !choosing {
        return Vec::new();
    }
    let mut options: Vec<String> = reply.lines().filter_map(list_item).collect();
    if options.is_empty()
        && let Some((_, after)) = reply.split_once("? |")
    {
        options = after.split('|').filter_map(label).collect();
    }
    if OPTIONS.contains(&options.len()) {
        options
    } else {
        Vec::new()
    }
}

/// The label of a line that is an item of a list.
fn list_item(line: &str) -> Option<String> {
    let line: &str = line.trim_start();
    let numbered: &str = line.trim_start_matches(|next: char| next.is_ascii_digit());
    let item: &str = if numbered.len() < line.len() {
        numbered
            .strip_prefix(". ")
            .or_else(|| numbered.strip_prefix(") "))?
    } else {
        line.strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))?
    };
    label(item)
}

/// The name of an option, without its format or the explanation that follows it.
fn label(item: &str) -> Option<String> {
    let plain: String = item.replace("**", "").replace('`', "");
    let name: &str = [" (", ":", " - ", " – ", " — "]
        .iter()
        .filter_map(|mark: &&str| plain.find(mark))
        .min()
        .map_or(plain.as_str(), |end: usize| &plain[..end])
        .trim()
        .trim_end_matches(['.', ',', ';']);
    let fits: bool = !name.is_empty() && name.chars().count() <= OPTION_CHARS;
    fits.then(|| name.to_string())
}
