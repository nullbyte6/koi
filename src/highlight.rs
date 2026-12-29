//! Tells which part of a program each stretch of a piece of code is, with the grammars
//! of syntect.

use std::sync::OnceLock;

use syntect::parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

/// Longest code that is examined, in bytes, as it is read again while a reply arrives.
const MAX_LENGTH: usize = 20_000;

/// Names that replies give to languages whose grammar goes by another one.
const ALIASES: [(&str, &str); 5] = [
    ("shell", "sh"),
    ("console", "sh"),
    ("csharp", "cs"),
    ("jsonc", "json"),
    ("pwsh", "powershell"),
];

/// Scopes of the grammars and the part that each one marks. The first that matches wins.
const SCOPES: [(&str, Role); 8] = [
    ("comment", Role::Comment),
    ("string", Role::Literal),
    ("constant", Role::Literal),
    ("keyword.operator", Role::Plain),
    ("keyword", Role::Keyword),
    ("storage", Role::Keyword),
    ("support.function", Role::Keyword),
    ("entity.name", Role::Keyword),
];

/// Part that a stretch of code plays.
#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    Plain,
    Keyword,
    Literal,
    Comment,
}

/// A stretch of code that plays one part.
pub struct Span<'a> {
    pub role: Role,
    pub text: &'a str,
}

/// The code cut into its parts, in order. All of it is plain when the language is not
/// known or the code is too long.
pub fn highlight<'a>(language: &str, code: &'a str) -> Vec<Span<'a>> {
    let whole = || {
        vec![Span {
            role: Role::Plain,
            text: code,
        }]
    };
    if code.len() > MAX_LENGTH {
        return whole();
    }
    let Some(syntax) = find_syntax(language) else {
        return whole();
    };
    parse(syntax, code).unwrap_or_else(whole)
}

/// Every grammar, loaded the first time one is needed.
fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

/// The grammar of a language, by its name or the extension of its files.
fn find_syntax(language: &str) -> Option<&'static SyntaxReference> {
    let wanted: String = language.to_lowercase();
    let token: &str = ALIASES
        .iter()
        .find(|(alias, _): &&(&str, &str)| *alias == wanted)
        .map_or(wanted.as_str(), |(_, token): &(&str, &str)| *token);
    syntaxes().find_syntax_by_token(token)
}

/// The parts of the code as the grammar reads it, or none if it cannot.
fn parse<'a>(syntax: &SyntaxReference, code: &'a str) -> Option<Vec<Span<'a>>> {
    let mut state: ParseState = ParseState::new(syntax);
    let mut stack: ScopeStack = ScopeStack::new();
    let mut spans: Vec<Span<'a>> = Vec::new();
    let mut start: usize = 0;
    let mut role: Role = Role::Plain;
    let mut line_start: usize = 0;
    for line in LinesWithEndings::from(code) {
        let changes: Vec<(usize, ScopeStackOp)> = state.parse_line(line, syntaxes()).ok()?;
        for (offset, change) in changes {
            stack.apply(&change).ok()?;
            let next: Role = role_of(&stack);
            let at: usize = line_start + offset;
            if next != role {
                push(&mut spans, role, &code[start..at]);
                start = at;
                role = next;
            }
        }
        line_start += line.len();
    }
    push(&mut spans, role, &code[start..]);
    Some(spans)
}

/// Adds a stretch of code, unless it is empty.
fn push<'a>(spans: &mut Vec<Span<'a>>, role: Role, text: &'a str) {
    if !text.is_empty() {
        spans.push(Span { role, text });
    }
}

/// The part that the innermost known scope of the stack marks.
fn role_of(stack: &ScopeStack) -> Role {
    static KNOWN: OnceLock<Vec<(Scope, Role)>> = OnceLock::new();
    let known: &Vec<(Scope, Role)> = KNOWN.get_or_init(|| {
        SCOPES
            .iter()
            .filter_map(|(name, role): &(&str, Role)| Some((Scope::new(name).ok()?, *role)))
            .collect()
    });
    stack
        .as_slice()
        .iter()
        .rev()
        .find_map(|scope: &Scope| {
            known
                .iter()
                .find(|(prefix, _): &&(Scope, Role)| prefix.is_prefix_of(*scope))
                .map(|(_, role): &(Scope, Role)| *role)
        })
        .unwrap_or(Role::Plain)
}
