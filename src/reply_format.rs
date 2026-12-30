//! Gives the interface the blocks of a reply written in Markdown, with its code colored.

use koi::chart::{self, Chart, Kind, Mark, Parameter, Series};
use koi::flowchart::{self, Flowchart, Link, Node, Shape};
use koi::form::{self, Control, Input, Output};
use koi::highlight::{self, Role, Span};
use koi::markdown::{self, Segment};
use slint::{
    Color, Model, ModelRc, SharedString, StyledText, StyledTextFromMarkdownError, VecModel,
};

use crate::{
    Diagram, DiagramLink, DiagramNode, Form, FormInput, FormResult, Plot, PlotMark, PlotParameter,
    PlotSeries, Reply, ReplyBlock, TableCell, TableRow,
};

/// Language of the code blocks that are drawn as flowcharts.
const DIAGRAM_LANGUAGE: &str = "mermaid";

/// Language of the code blocks that are drawn as charts.
const CHART_LANGUAGE: &str = "chart";

/// Language of the code blocks that are drawn as forms.
const FORM_LANGUAGE: &str = "widget";

/// Least and most characters that a column of a table counts as when sharing its width.
const COLUMN_CHARACTERS: (usize, usize) = (9, 40);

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
        Segment::Code { .. } | Segment::Table { .. } => true,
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
        Segment::Code {
            language,
            code,
            closed,
        } => closed
            .then(|| drawing(&language, &code))
            .flatten()
            .unwrap_or_else(|| code_block(language, code, colors)),
        Segment::Table { rows, code } => ReplyBlock {
            is_table: true,
            rows: table(rows),
            code: code.into(),
            ..ReplyBlock::default()
        },
    }
}

/// The rows of a table as the interface understands them, with its header in bold. Each
/// column takes a share of the width after the longest of its cells.
fn table(rows: Vec<Vec<String>>) -> ModelRc<TableRow> {
    let columns: usize = rows.first().map_or(0, Vec::len);
    let weights: Vec<usize> = (0..columns)
        .map(|column: usize| {
            rows.iter()
                .map(|row: &Vec<String>| row[column].chars().count())
                .max()
                .unwrap_or_default()
                .clamp(COLUMN_CHARACTERS.0, COLUMN_CHARACTERS.1)
        })
        .collect();
    let total: f32 = weights.iter().sum::<usize>() as f32;
    let rows: Vec<TableRow> = rows
        .iter()
        .enumerate()
        .map(|(index, row): (usize, &Vec<String>)| {
            let cells: Vec<TableCell> = row
                .iter()
                .zip(&weights)
                .map(|(cell, weight): (&String, &usize)| {
                    let markdown: String = if index == 0 && !cell.is_empty() {
                        format!("**{}**", cell.replace("**", ""))
                    } else {
                        cell.clone()
                    };
                    TableCell {
                        text: styled(&markdown, cell),
                        share: *weight as f32 / total,
                    }
                })
                .collect();
            TableRow {
                cells: ModelRc::new(VecModel::from(cells)),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// The block that draws a finished block of code describing a flowchart, a chart or a form.
fn drawing(language: &str, code: &str) -> Option<ReplyBlock> {
    match language {
        DIAGRAM_LANGUAGE => flowchart::read(code).map(|flowchart: Flowchart| ReplyBlock {
            is_diagram: true,
            diagram: diagram(flowchart),
            ..ReplyBlock::default()
        }),
        CHART_LANGUAGE => chart::read(code, &[]).map(|chart: Chart| ReplyBlock {
            is_chart: true,
            plot: plot(code, chart),
            ..ReplyBlock::default()
        }),
        FORM_LANGUAGE => form::read(code, &[]).map(|read: form::Form| ReplyBlock {
            is_form: true,
            form: shown_form(code, read),
            ..ReplyBlock::default()
        }),
        _ => None,
    }
}

/// A block with the code colored.
fn code_block(language: String, code: String, colors: Colors) -> ReplyBlock {
    ReplyBlock {
        is_code: true,
        text: styled(&colored(&language, &code, colors), &code),
        language: language.into(),
        code: code.into(),
        ..ReplyBlock::default()
    }
}

/// The flowchart as the interface understands it.
fn diagram(chart: Flowchart) -> Diagram {
    let nodes: Vec<DiagramNode> = chart
        .nodes
        .into_iter()
        .map(|node: Node| DiagramNode {
            label: node.label.into(),
            rounded: matches!(node.shape, Shape::Rounded | Shape::Circle),
            circle: node.shape == Shape::Circle,
            outline: node.outline.into(),
            x: node.x,
            y: node.y,
            width: node.width,
            height: node.height,
        })
        .collect();
    let links: Vec<DiagramLink> = chart
        .links
        .into_iter()
        .map(|link: Link| DiagramLink {
            line: link.line.into(),
            head: link.head.into(),
            label: link.label.into(),
            label_x: link.label_x,
            label_y: link.label_y,
        })
        .collect();
    Diagram {
        width: chart.width,
        height: chart.height,
        nodes: ModelRc::new(VecModel::from(nodes)),
        links: ModelRc::new(VecModel::from(links)),
    }
}

/// The chart of `code` with its parameters moved to these values.
pub fn redraw(code: SharedString, first: f32, second: f32, third: f32) -> Plot {
    let chosen: [f64; 3] = [first.into(), second.into(), third.into()];
    chart::read(&code, &chosen)
        .map(|chart: Chart| plot(&code, chart))
        .unwrap_or_default()
}

/// The chart as the interface understands it, with the code that draws it.
fn plot(code: &str, chart: Chart) -> Plot {
    let series: Vec<PlotSeries> = chart
        .series
        .into_iter()
        .map(|series: Series| PlotSeries {
            name: series.name.into(),
            path: series.path.into(),
        })
        .collect();
    let parameters: Vec<PlotParameter> = chart
        .parameters
        .into_iter()
        .map(|parameter: Parameter| PlotParameter {
            name: parameter.name.into(),
            from: parameter.from as f32,
            to: parameter.to as f32,
            value: parameter.value as f32,
        })
        .collect();
    Plot {
        code: code.into(),
        parameters: ModelRc::new(VecModel::from(parameters)),
        title: chart.title.into(),
        bars: chart.kind == Kind::Bars,
        width: chart.width,
        height: chart.height,
        grid: chart.grid.into(),
        axis: chart.axis.into(),
        values: marks(chart.values),
        labels: marks(chart.labels),
        series: ModelRc::new(VecModel::from(series)),
    }
}

/// The texts of an axis as the interface understands them.
fn marks(marks: Vec<Mark>) -> ModelRc<PlotMark> {
    let marks: Vec<PlotMark> = marks
        .into_iter()
        .map(|mark: Mark| PlotMark {
            text: mark.text.into(),
            x: mark.x,
            y: mark.y,
        })
        .collect();
    ModelRc::new(VecModel::from(marks))
}

/// The form with the control at `index` moved to `value`.
pub fn change_form(shown: Form, index: i32, value: f32) -> Form {
    let mut chosen: Vec<f64> = chosen_values(&shown);
    if let Some(moved) = usize::try_from(index)
        .ok()
        .and_then(|index: usize| chosen.get_mut(index))
    {
        *moved = value.into();
    }
    form::read(&shown.code, &chosen)
        .map(|read: form::Form| shown_form(&shown.code, read))
        .unwrap_or(shown)
}

/// The message that the button of the form sends.
pub fn form_message(shown: &Form) -> Option<String> {
    form::read(&shown.code, &chosen_values(shown))?.message()
}

/// The values of the controls of the form, in their order.
fn chosen_values(shown: &Form) -> Vec<f64> {
    shown
        .inputs
        .iter()
        .map(|input: FormInput| input.value.into())
        .collect()
}

/// The form as the interface understands it, with the code that describes it.
fn shown_form(code: &str, read: form::Form) -> Form {
    let inputs: Vec<FormInput> = read
        .inputs
        .into_iter()
        .map(|input: Input| {
            let (check, from, to, step): (bool, f64, f64, f64) = match input.control {
                Control::Slider { from, to, step } => (false, from, to, step),
                Control::Check => (true, 0.0, 1.0, 1.0),
            };
            FormInput {
                label: input.label.into(),
                check,
                from: from as f32,
                to: to as f32,
                step: step as f32,
                value: input.value as f32,
                shown: input.shown.into(),
            }
        })
        .collect();
    let results: Vec<FormResult> = read
        .results
        .into_iter()
        .map(|result: Output| FormResult {
            label: result.label.into(),
            shown: result.shown.into(),
        })
        .collect();
    Form {
        code: code.into(),
        title: read.title.into(),
        inputs: ModelRc::new(VecModel::from(inputs)),
        results: ModelRc::new(VecModel::from(results)),
        button: read.button.into(),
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
