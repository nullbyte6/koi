//! Reads the charts that a reply writes in a `chart` block, with bars, lines or functions
//! of `x`, and decides where each part is drawn.
//!
//! A block holds one setting per line: `type: bar` or `type: line`, `title: …`,
//! `labels: a, b, c`, and then either one `name: 1, 2, 3` line per series or one `y = …`
//! line per function, whose range is `x: -5..5`. A line such as `a: -3..3` gives the
//! functions a parameter that the user moves.

pub(crate) mod expression;
mod layout;
mod parse;

/// How the values are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bars,
    Lines,
}

/// A text of the drawing, centered on `x` and `y`. A text of the vertical axis ends at `x`
/// instead.
pub struct Mark {
    pub text: String,
    pub x: f32,
    pub y: f32,
}

/// A series as the path that draws it: filled bars or a stroked line.
pub struct Series {
    pub name: String,
    pub path: String,
}

/// A number of the functions that the user moves between `from` and `to`.
#[derive(Clone)]
pub struct Parameter {
    pub name: String,
    pub from: f64,
    pub to: f64,
    pub value: f64,
}

/// A chart ready to be drawn.
pub struct Chart {
    pub title: String,
    pub kind: Kind,
    pub width: f32,
    pub height: f32,
    pub grid: String,
    pub axis: String,
    pub values: Vec<Mark>,
    pub labels: Vec<Mark>,
    pub series: Vec<Series>,
    pub parameters: Vec<Parameter>,
}

/// The chart that `code` describes, or none if it cannot be drawn. `chosen` holds the
/// values of the first parameters, in the order they are written; the others start at
/// their own.
pub fn read(code: &str, chosen: &[f64]) -> Option<Chart> {
    parse::data(code, chosen).map(layout::arrange)
}
