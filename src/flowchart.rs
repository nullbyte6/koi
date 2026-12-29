//! Reads the flowcharts that a reply writes in Mermaid and decides where each part is
//! drawn, so that the interface only has to draw them.

mod layout;
mod parse;

/// Outline of a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Box,
    Rounded,
    Decision,
    Circle,
}

/// Which way the chart flows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Down,
    Right,
}

/// A node with its place in the drawing. `outline` is the path of a decision, in the
/// coordinates of the node, and empty for the other shapes.
pub struct Node {
    pub label: String,
    pub shape: Shape,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub outline: String,
}

/// A link as the paths of its line and of its arrow head, with the place of its label.
pub struct Link {
    pub line: String,
    pub head: String,
    pub label: String,
    pub label_x: f32,
    pub label_y: f32,
}

/// A chart ready to be drawn.
pub struct Flowchart {
    pub width: f32,
    pub height: f32,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
}

/// The chart that `code` describes, or none if it is not a flowchart that can be drawn.
pub fn read(code: &str) -> Option<Flowchart> {
    parse::graph(code).map(layout::arrange)
}
