//! Gives the interface the blocks of a reply written in Markdown, with its code colored.

use koi::highlight::{self, Role, Span};
use koi::markdown::{self, Segment};
use slint::{Color, ModelRc, SharedString, StyledText, StyledTextFromMarkdownError, VecModel};

use crate::{Reply, ReplyBlock};

/// Colors of the theme that mark the parts of the code.
#[derive(Clone, Copy)]
struct Colors {
    accent: Color,
    foreground: Color,
    gray: Color,
}

impl Colors {
    /// Color of a part, or none for the plain code.
    fn of(self, role: Role) -> Option<Color> {
        match role {
            Role::Plain => None,
            Role::Keyword => Some(self.accent),
            Role::Literal => Some(self.accent.mix(&self.foreground, 0.5)),
            Role::Comment => Some(self.gray),
        }
    }
}

/// The blocks that draw a reply. `wide` asks for all the width there is, as code and lists
/// take more of it than their source.
pub fn parse(content: SharedString, accent: Color, foreground: Color, gray: Color) -> Reply {
    let colors: Colors = Colors {
        accent,
        foreground,
        gray,
    };
    let segments: Vec<Segment> = markdown::split(&content);
    let wide: bool = segments.iter().any(|segment: &Segment| match segment {
        Segment::Code { .. } => true,
        Segment::Prose(text) => text.lines().any(is_list_item),
    });
    let blocks: Vec<ReplyBlock> = segments
        .into_iter()
        .map(|segment: Segment| block(segment, colors))
        .collect();
    Reply {
        wide,
        blocks: ModelRc::new(VecModel::from(blocks)),
    }
}

/// Whether the line is an item of a list.
fn is_list_item(line: &str) -> bool {
    let line: &str = line.trim_start();
    let numbered: bool = line
        .trim_start_matches(|next: char| next.is_ascii_digit())
        .starts_with(". ")
        && line.starts_with(|first: char| first.is_ascii_digit());
    numbered || line.starts_with("- ") || line.starts_with("* ")
}

/// One block as the interface understands it. Prose that cannot be formatted is shown as
/// it is.
fn block(segment: Segment, colors: Colors) -> ReplyBlock {
    match segment {
        Segment::Prose(text) => ReplyBlock {
            is_code: false,
            text: styled(&text, &text),
            ..ReplyBlock::default()
        },
        Segment::Code { language, code } => ReplyBlock {
            is_code: true,
            text: styled(&colored(&language, &code, colors), &code),
            language: language.into(),
            code: code.into(),
        },
    }
}

/// The Markdown drawn with its format, or the `plain` text if it cannot be.
fn styled(markdown: &str, plain: &str) -> StyledText {
    StyledText::from_markdown(markdown)
        .unwrap_or_else(|_: StyledTextFromMarkdownError| StyledText::from_plain_text(plain))
}

/// Markdown that draws the code as written, with each of its parts in its color.
fn colored(language: &str, code: &str, colors: Colors) -> String {
    highlight::highlight(language, code)
        .into_iter()
        .map(|span: Span<'_>| match colors.of(span.role) {
            Some(color) => format!(
                "<font color=\"#{:02x}{:02x}{:02x}\">{}</font>",
                color.red(),
                color.green(),
                color.blue(),
                literal(span.text)
            ),
            None => literal(span.text),
        })
        .collect()
}

/// The text so that Markdown reads all of it as it is: punctuation is escaped, and spaces
/// and line breaks are written as entities, which are neither trimmed nor joined.
fn literal(text: &str) -> String {
    let mut written: String = String::with_capacity(text.len());
    for next in text.chars() {
        match next {
            ' ' => written.push_str("&#32;"),
            '\t' => written.push_str(&"&#32;".repeat(4)),
            '\n' => written.push_str("&#10;"),
            '\r' => {}
            mark if mark.is_ascii_punctuation() => {
                written.push('\\');
                written.push(mark);
            }
            other => written.push(other),
        }
    }
    written
}
