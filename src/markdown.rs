//! Splits a reply written in Markdown into prose, code blocks and tables, and rewrites the
//! text into the part of Markdown that the interface can draw.

use std::iter::Peekable;
use std::str::Chars;

use crate::math;

/// Paragraph with nothing to see, which leaves the space of an empty line.
const SPACER: &str = "\u{a0}";

/// A stretch of a reply that is drawn in one way.
pub enum Segment {
    Prose(String),
    Code {
        language: String,
        code: String,
        closed: bool,
    },
    Table {
        rows: Vec<Vec<String>>,
        code: String,
    },
}

/// The segments of a reply, in order. A code block left open, as while the reply is still
/// arriving, runs to the end. A table also keeps its lines as written, to copy them.
pub fn split(reply: &str) -> Vec<Segment> {
    let readable: String = math::readable_markdown(reply);
    let lines: Vec<&str> = readable.lines().collect();
    let mut segments: Vec<Segment> = Vec::new();
    let mut prose: Vec<String> = Vec::new();
    let mut next: usize = 0;
    while next < lines.len() {
        if let Some(fence) = Fence::opened_by(lines[next]) {
            close_prose(&mut prose, &mut segments);
            let (block, taken): (Segment, usize) = fence.read(&lines[next + 1..]);
            segments.push(block);
            next += 1 + taken;
        } else if starts_table(&lines[next..]) {
            close_prose(&mut prose, &mut segments);
            let (block, taken): (Segment, usize) = read_table(&lines[next..]);
            segments.push(block);
            next += taken;
        } else {
            prose.push(simplify(lines[next]));
            next += 1;
        }
    }
    close_prose(&mut prose, &mut segments);
    segments
}

/// The line that opens a code block.
struct Fence<'a> {
    mark: char,
    length: usize,
    indent: usize,
    language: &'a str,
}

impl<'a> Fence<'a> {
    /// The fence that `line` opens, if it opens one.
    fn opened_by(line: &'a str) -> Option<Self> {
        let rest: &str = line.trim_start();
        let mark: char = rest
            .chars()
            .next()
            .filter(|first: &char| matches!(first, '`' | '~'))?;
        let length: usize = rest.chars().take_while(|next: &char| *next == mark).count();
        let info: &str = rest[length..].trim();
        if length < 3 || (mark == '`' && info.contains('`')) {
            return None;
        }
        Some(Self {
            mark,
            length,
            indent: line.len() - rest.len(),
            language: info.split_whitespace().next().unwrap_or_default(),
        })
    }

    /// Whether `line` closes the block that this fence opened.
    fn is_closed_by(&self, line: &str) -> bool {
        let rest: &str = line.trim();
        rest.len() >= self.length && rest.chars().all(|next: char| next == self.mark)
    }

    /// The block made of the `lines` after the fence, and how many of them it takes.
    fn read(&self, lines: &[&str]) -> (Segment, usize) {
        let end: Option<usize> = lines.iter().position(|line: &&str| self.is_closed_by(line));
        let code: Vec<&str> = lines[..end.unwrap_or(lines.len())]
            .iter()
            .map(|line: &&str| outdent(line, self.indent))
            .collect();
        let block: Segment = Segment::Code {
            language: self.language.to_string(),
            code: code.join("\n"),
            closed: end.is_some(),
        };
        (block, end.map_or(lines.len(), |end: usize| end + 1))
    }
}

/// The line without up to `indent` of its leading spaces.
fn outdent(line: &str, indent: usize) -> &str {
    let spaces: usize = line.len() - line.trim_start_matches(' ').len();
    &line[spaces.min(indent)..]
}

/// Whether the lines begin with the header of a table and the line under it.
fn starts_table(lines: &[&str]) -> bool {
    let [header, divider, ..] = lines else {
        return false;
    };
    let divider: &str = divider.trim();
    header.trim_start().starts_with('|')
        && divider.starts_with('|')
        && divider.contains('-')
        && divider
            .chars()
            .all(|next: char| matches!(next, '|' | '-' | ':' | ' '))
}

/// The table at the start of the lines, and how many of them it takes. The first of its
/// rows is the header, and all have as many cells as it.
fn read_table(lines: &[&str]) -> (Segment, usize) {
    let written: Vec<&str> = lines
        .iter()
        .map(|line: &&str| line.trim())
        .take_while(|line: &&str| line.starts_with('|'))
        .collect();
    let columns: usize = cells(written[0]).len();
    let rows: Vec<Vec<String>> = written
        .iter()
        .enumerate()
        .filter(|(index, _): &(usize, &&str)| *index != 1)
        .map(|(_, line): (usize, &&str)| {
            let mut row: Vec<String> = cells(line);
            row.resize(columns, String::new());
            row
        })
        .collect();
    let block: Segment = Segment::Table {
        rows,
        code: written.join("\n"),
    };
    (block, written.len())
}

/// The cells of a row. A bar parts two of them unless it is escaped or inside inline code.
fn cells(row: &str) -> Vec<String> {
    let mut cells: Vec<String> = Vec::new();
    let mut cell: String = String::new();
    let mut in_code: bool = false;
    let mut characters: Peekable<Chars<'_>> =
        row.strip_prefix('|').unwrap_or(row).chars().peekable();
    while let Some(next) = characters.next() {
        match next {
            '\\' if characters.peek() == Some(&'|') => cell.extend(characters.next()),
            '|' if !in_code => cells.push(std::mem::take(&mut cell)),
            _ => {
                in_code ^= next == '`';
                cell.push(next);
            }
        }
    }
    if !cell.trim().is_empty() {
        cells.push(cell);
    }
    cells
        .iter()
        .map(|cell: &String| escape(cell.trim()))
        .collect()
}

/// Adds the prose gathered so far, if it says anything, and empties it.
fn close_prose(prose: &mut Vec<String>, segments: &mut Vec<Segment>) {
    let text: String = space_paragraphs(prose);
    if !text.is_empty() {
        segments.push(Segment::Prose(text));
    }
    prose.clear();
}

/// Joins the lines, keeping an empty line between paragraphs. Indented lines continue a
/// list, which a spacer would break.
fn space_paragraphs(lines: &[String]) -> String {
    let mut text: String = String::new();
    let mut parted: bool = false;
    for line in lines {
        if line.trim().is_empty() {
            parted = !text.is_empty();
            continue;
        }
        if parted && !line.starts_with(' ') {
            text.push_str(&format!("\n\n{SPACER}\n\n"));
        } else if parted {
            text.push_str("\n\n");
        } else if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
        parted = false;
    }
    text
}

/// Rewrites a line of prose: headings turn bold, quotes lose their mark, rules empty the
/// line and task boxes turn into characters.
fn simplify(line: &str) -> String {
    let mut rest: &str = line;
    while let Some(quoted) = rest.trim_start().strip_prefix('>') {
        rest = quoted.strip_prefix(' ').unwrap_or(quoted);
    }
    if is_rule(rest) {
        return String::new();
    }
    if let Some(title) = heading(rest) {
        return format!("**{}**", escape(&title.replace("**", "")));
    }
    let boxed: String =
        rest.replacen("- [ ] ", "- \u{2610} ", 1)
            .replacen("- [x] ", "- \u{2611} ", 1);
    escape(&boxed)
}

/// Whether the line only draws a horizontal rule.
fn is_rule(line: &str) -> bool {
    let marks: Vec<char> = line.chars().filter(|next: &char| *next != ' ').collect();
    marks.len() >= 3
        && matches!(marks[0], '-' | '*' | '_')
        && marks.iter().all(|next: &char| *next == marks[0])
}

/// The title of a heading line.
fn heading(line: &str) -> Option<&str> {
    let rest: &str = line.trim_start().trim_start_matches('#');
    let level: usize = line.trim_start().len() - rest.len();
    let title: &str = rest.strip_prefix(' ')?.trim();
    ((1..=6).contains(&level) && !title.is_empty()).then_some(title)
}

/// Keeps HTML, links and images as written, so that addresses stay in sight. Inline code
/// is left alone.
fn escape(line: &str) -> String {
    let mut escaped: String = String::with_capacity(line.len());
    let mut in_code: bool = false;
    for next in line.chars() {
        match next {
            '`' => in_code = !in_code,
            '<' if !in_code => escaped.push('\\'),
            '(' if !in_code && escaped.ends_with(']') => escaped.push('\\'),
            '[' if !in_code && escaped.ends_with('!') => {
                escaped.pop();
            }
            _ => {}
        }
        escaped.push(next);
    }
    escaped
}
