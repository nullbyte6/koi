//! Writes the formulas that a reply gives in TeX with plain characters, since the interface
//! cannot typeset them. Code is left as written.

use std::iter::Peekable;
use std::str::Chars;

/// What opens and closes a formula, longest first.
const DELIMITERS: [(&str, &str); 3] = [("$$", "$$"), ("\\[", "\\]"), ("\\(", "\\)")];

/// Commands that stand for one symbol or one word.
const SYMBOLS: [(&str, &str); 64] = [
    ("times", "×"),
    ("cdot", "·"),
    ("div", "÷"),
    ("pm", "±"),
    ("mp", "∓"),
    ("approx", "≈"),
    ("neq", "≠"),
    ("ne", "≠"),
    ("leq", "≤"),
    ("le", "≤"),
    ("geq", "≥"),
    ("ge", "≥"),
    ("equiv", "≡"),
    ("sim", "∼"),
    ("propto", "∝"),
    ("infty", "∞"),
    ("to", "→"),
    ("rightarrow", "→"),
    ("leftarrow", "←"),
    ("Rightarrow", "⇒"),
    ("implies", "⇒"),
    ("iff", "⇔"),
    ("sum", "∑"),
    ("prod", "∏"),
    ("int", "∫"),
    ("partial", "∂"),
    ("nabla", "∇"),
    ("in", "∈"),
    ("notin", "∉"),
    ("cup", "∪"),
    ("cap", "∩"),
    ("subset", "⊂"),
    ("forall", "∀"),
    ("exists", "∃"),
    ("angle", "∠"),
    ("circ", "∘"),
    ("degree", "°"),
    ("ldots", "…"),
    ("dots", "…"),
    ("cdots", "⋯"),
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ε"),
    ("varepsilon", "ε"),
    ("theta", "θ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("pi", "π"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("phi", "φ"),
    ("varphi", "φ"),
    ("omega", "ω"),
    ("Delta", "Δ"),
    ("Sigma", "Σ"),
    ("Omega", "Ω"),
    ("Phi", "Φ"),
    ("Pi", "Π"),
    ("Theta", "Θ"),
    ("quad", "  "),
    ("qquad", "    "),
];

/// Characters that have a raised form, followed by it.
const RAISED: &str = "0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺-⁻=⁼(⁽)⁾nⁿiⁱxˣkᵏaᵃbᵇmᵐtᵗ";

/// Characters that have a lowered form, followed by it.
const LOWERED: &str = "0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊-₋=₌(₍)₎aₐeₑoₒxₓiᵢjⱼkₖmₘnₙtₜ";

/// Characters that Markdown would read as format inside a formula.
const MARKS: [char; 5] = ['*', '_', '[', ']', '<'];

/// The text with its formulas written with plain characters.
pub fn readable(text: &str) -> String {
    rewrite(text, str::to_string)
}

/// The same for text that is read as Markdown, so that no formula turns into format.
pub fn readable_markdown(text: &str) -> String {
    rewrite(text, escape)
}

/// Copies the text, passing every formula through `finish` once it is converted.
fn rewrite(text: &str, finish: impl Fn(&str) -> String) -> String {
    let mut written: String = String::with_capacity(text.len());
    let mut rest: &str = text;
    while let Some(next) = rest.chars().next() {
        if let Some(code) = code_at(rest) {
            written.push_str(code);
            rest = &rest[code.len()..];
        } else if let Some((formula, length)) = formula_at(rest) {
            written.push_str(&finish(&convert(formula.trim())));
            rest = &rest[length..];
        } else if rest.starts_with("\\$") {
            written.push('$');
            rest = &rest[2..];
        } else {
            written.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    written
}

/// The code that starts the text, up to the marks that close it or else to the end.
fn code_at(text: &str) -> Option<&str> {
    let mark: char = text
        .chars()
        .next()
        .filter(|first: &char| matches!(first, '`' | '~'))?;
    let length: usize = text.chars().take_while(|next: &char| *next == mark).count();
    if mark == '~' && length < 3 {
        return None;
    }
    let fence: &str = &text[..length];
    let end: usize = text[length..]
        .find(fence)
        .map_or(text.len(), |found: usize| found + 2 * length);
    Some(&text[..end])
}

/// The formula that starts the text and the bytes that it takes with its delimiters.
fn formula_at(text: &str) -> Option<(&str, usize)> {
    for (open, close) in DELIMITERS {
        if let Some(inside) = text.strip_prefix(open) {
            let end: usize = inside.find(close)?;
            return Some((&inside[..end], open.len() + end + close.len()));
        }
    }
    inline_at(text)
}

/// A formula between single dollars. Amounts of money are not taken for one: the formula
/// cannot start or end with a space, nor be followed by a digit.
fn inline_at(text: &str) -> Option<(&str, usize)> {
    let inside: &str = text.strip_prefix('$')?;
    let line: &str = inside.lines().next()?;
    let end: usize = line.find('$')?;
    let formula: &str = &line[..end];
    let tight: bool = !formula.is_empty()
        && !formula.starts_with(char::is_whitespace)
        && !formula.ends_with(char::is_whitespace);
    let money: bool = inside[end + 1..].starts_with(|next: char| next.is_ascii_digit());
    (tight && !money).then_some((formula, end + 2))
}

/// The TeX of a formula as plain characters.
fn convert(formula: &str) -> String {
    let mut characters: Peekable<Chars<'_>> = formula.chars().peekable();
    convert_until(&mut characters, None)
}

/// Converts what is left, or what comes before the `closing` character.
fn convert_until(characters: &mut Peekable<Chars<'_>>, closing: Option<char>) -> String {
    let mut written: String = String::new();
    while let Some(next) = characters.next() {
        if Some(next) == closing {
            break;
        }
        match next {
            '\\' => written.push_str(&command(characters)),
            '{' => written.push_str(&convert_until(characters, Some('}'))),
            '^' => written.push_str(&script(&argument(characters), RAISED, '^')),
            '_' => written.push_str(&script(&argument(characters), LOWERED, '_')),
            '&' | '~' => written.push(' '),
            other => written.push(other),
        }
    }
    written
}

/// The next argument of a command: a group, another command or a single character.
fn argument(characters: &mut Peekable<Chars<'_>>) -> String {
    while characters.next_if_eq(&' ').is_some() {}
    match characters.next() {
        Some('{') => convert_until(characters, Some('}')),
        Some('\\') => command(characters),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// Converts the command whose backslash was just read.
fn command(characters: &mut Peekable<Chars<'_>>) -> String {
    let mut name: String = String::new();
    while let Some(letter) = characters.next_if(char::is_ascii_alphabetic) {
        name.push(letter);
    }
    match name.as_str() {
        "" => escaped(characters.next()),
        "frac" | "dfrac" | "tfrac" => {
            let above: String = grouped(&argument(characters));
            let below: String = grouped(&argument(characters));
            format!("{above}/{below}")
        }
        "sqrt" => root(characters),
        "text" | "mathrm" | "mathbf" | "mathit" | "boxed" | "operatorname" | "mathbb" => {
            argument(characters)
        }
        "left" | "right" => {
            characters.next_if_eq(&'.');
            String::new()
        }
        "begin" | "end" => {
            argument(characters);
            String::new()
        }
        "pmod" => format!("(mod {})", argument(characters)),
        "bmod" => "mod".to_string(),
        _ => symbol(&name),
    }
}

/// What a backslash before a character that is not a letter writes.
fn escaped(next: Option<char>) -> String {
    match next {
        Some('\\') => "\n".to_string(),
        Some(',' | ';' | ':' | ' ') => " ".to_string(),
        Some('!') | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// The symbol of a command, or its name, as for `sin` or `log`.
fn symbol(name: &str) -> String {
    SYMBOLS
        .iter()
        .find(|(known, _): &&(&str, &str)| *known == name)
        .map_or(name, |(_, symbol): &(&str, &str)| symbol)
        .to_string()
}

/// A square root, or one with the degree given between brackets.
fn root(characters: &mut Peekable<Chars<'_>>) -> String {
    let degree: String = if characters.next_if_eq(&'[').is_some() {
        script(&convert_until(characters, Some(']')), RAISED, '^')
    } else {
        String::new()
    };
    format!("{degree}√{}", grouped(&argument(characters)))
}

/// The expression between parentheses if it has more than one term.
fn grouped(expression: &str) -> String {
    let single: bool = expression
        .chars()
        .all(|next: char| next.is_alphanumeric() || matches!(next, ',' | '.' | '²' | '³'));
    if single {
        expression.to_string()
    } else {
        format!("({expression})")
    }
}

/// An exponent or index, with raised or lowered characters when all of it has them.
fn script(content: &str, forms: &str, mark: char) -> String {
    if content == "∘" && mark == '^' {
        return "°".to_string();
    }
    let converted: Option<String> = content
        .chars()
        .map(|next: char| form_of(next, forms))
        .collect();
    match converted {
        Some(converted) => converted,
        None => format!("{mark}{}", grouped(content)),
    }
}

/// The form of a character in a list of pairs.
fn form_of(character: char, forms: &str) -> Option<char> {
    let mut pairs: Chars<'_> = forms.chars();
    while let (Some(plain), Some(form)) = (pairs.next(), pairs.next()) {
        if plain == character {
            return Some(form);
        }
    }
    None
}

/// Puts a backslash before the characters that Markdown would read as format.
fn escape(formula: &str) -> String {
    let mut escaped: String = String::with_capacity(formula.len());
    for next in formula.chars() {
        if MARKS.contains(&next) {
            escaped.push('\\');
        }
        escaped.push(next);
    }
    escaped
}
