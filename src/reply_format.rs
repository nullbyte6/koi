//! Gives the interface the blocks of a reply written in Markdown.

use koi::markdown::{self, Segment};
use slint::{ModelRc, SharedString, StyledText, StyledTextFromMarkdownError, VecModel};

use crate::{Reply, ReplyBlock};

/// The blocks that draw a reply. `wide` asks for all the width there is, as code and lists
/// take more of it than their source.
pub fn parse(content: SharedString) -> Reply {
    let segments: Vec<Segment> = markdown::split(&content);
    let wide: bool = segments.iter().any(|segment: &Segment| match segment {
        Segment::Code { .. } => true,
        Segment::Prose(text) => text.lines().any(is_list_item),
    });
    let blocks: Vec<ReplyBlock> = segments.into_iter().map(block).collect();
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
fn block(segment: Segment) -> ReplyBlock {
    match segment {
        Segment::Prose(text) => ReplyBlock {
            is_code: false,
            text: StyledText::from_markdown(&text).unwrap_or_else(
                |_: StyledTextFromMarkdownError| StyledText::from_plain_text(&text),
            ),
            ..ReplyBlock::default()
        },
        Segment::Code { language, code } => ReplyBlock {
            is_code: true,
            language: language.into(),
            code: code.into(),
            ..ReplyBlock::default()
        },
    }
}
