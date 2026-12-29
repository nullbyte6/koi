//! Reads the part of Mermaid that describes flowcharts.

use std::str::SplitWhitespace;

use super::{Direction, Shape};

/// Most nodes of a chart that is still readable when drawn.
const MAX_NODES: usize = 40;

/// What surrounds the label of a node, the longest first, with the shape that it gives.
const WRAPPERS: [(&str, &str, Shape); 9] = [
    ("((", "))", Shape::Circle),
    ("([", "])", Shape::Rounded),
    ("[[", "]]", Shape::Box),
    ("[(", ")]", Shape::Rounded),
    ("{{", "}}", Shape::Decision),
    ("{", "}", Shape::Decision),
    ("[", "]", Shape::Box),
    ("(", ")", Shape::Rounded),
    (">", "]", Shape::Box),
];

/// Lines that only change the look or grouping of a chart, which are left out.
const IGNORED: [&str; 8] = [
    "style ",
    "classDef ",
    "class ",
    "linkStyle ",
    "click ",
    "subgraph",
    "direction ",
    "%%",
];

/// A node as written.
pub struct Vertex {
    pub id: String,
    pub label: String,
    pub shape: Shape,
}

/// A link between two nodes, given by their positions in the list.
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub arrow: bool,
}

/// What a chart says, before deciding where anything goes.
pub struct Graph {
    pub direction: Direction,
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
}

/// The graph of a flowchart, or none if any of it cannot be understood.
pub fn graph(code: &str) -> Option<Graph> {
    let lines: Vec<&str> = code
        .split(['\n', ';'])
        .map(str::trim)
        .filter(|line: &&str| !line.is_empty() && !is_ignored(line))
        .collect();
    let (header, statements): (&&str, &[&str]) = lines.split_first()?;
    let mut graph: Graph = Graph {
        direction: direction(header)?,
        vertices: Vec::new(),
        edges: Vec::new(),
    };
    for statement in statements {
        read_statement(statement, &mut graph)?;
    }
    let drawable: bool = (1..=MAX_NODES).contains(&graph.vertices.len());
    drawable.then_some(graph)
}

/// Whether a line says nothing about the nodes or the links.
fn is_ignored(line: &str) -> bool {
    line == "end" || IGNORED.iter().any(|start: &&str| line.starts_with(start))
}

/// The direction that the first line of a flowchart gives.
fn direction(header: &str) -> Option<Direction> {
    let mut words: SplitWhitespace<'_> = header.split_whitespace();
    if !matches!(words.next()?, "graph" | "flowchart") {
        return None;
    }
    match words.next() {
        Some("LR" | "RL") => Some(Direction::Right),
        _ => Some(Direction::Down),
    }
}

/// Reads groups of nodes joined by links, as in `A & B --> C -->|yes| D`.
fn read_statement(statement: &str, graph: &mut Graph) -> Option<()> {
    let (mut sources, mut rest): (Vec<usize>, &str) = read_group(statement, graph)?;
    while !rest.is_empty() {
        let (label, arrow, after): (String, bool, &str) = read_link(rest)?;
        let (targets, after): (Vec<usize>, &str) = read_group(after, graph)?;
        for from in &sources {
            for to in &targets {
                graph.edges.push(Edge {
                    from: *from,
                    to: *to,
                    label: label.clone(),
                    arrow,
                });
            }
        }
        sources = targets;
        rest = after;
    }
    Some(())
}

/// Reads one node, or several joined by `&`, and returns them with what follows.
fn read_group<'a>(text: &'a str, graph: &mut Graph) -> Option<(Vec<usize>, &'a str)> {
    let mut found: Vec<usize> = Vec::new();
    let mut rest: &str = text;
    loop {
        let (node, after): (usize, &str) = read_node(rest.trim_start(), graph)?;
        found.push(node);
        rest = after.trim_start();
        match rest.strip_prefix('&') {
            Some(more) => rest = more,
            None => return Some((found, rest)),
        }
    }
}

/// Reads a node, adding it to the graph or completing the one with the same name.
fn read_node<'a>(text: &'a str, graph: &mut Graph) -> Option<(usize, &'a str)> {
    let end: usize = text
        .find(|next: char| !next.is_alphanumeric() && next != '_')
        .unwrap_or(text.len());
    let (id, mut rest): (&str, &str) = text.split_at(end);
    if id.is_empty() {
        return None;
    }
    let mut written: Option<(String, Shape)> = None;
    for (open, close, shape) in WRAPPERS {
        if let Some(inside) = rest.strip_prefix(open) {
            let (label, after): (String, &str) = read_label(inside, close)?;
            written = Some((label, shape));
            rest = after;
            break;
        }
    }
    if let Some(class) = rest.strip_prefix(":::") {
        rest = class.trim_start_matches(|next: char| next.is_alphanumeric() || next == '_');
    }
    let index: usize = graph
        .vertices
        .iter()
        .position(|vertex: &Vertex| vertex.id == id)
        .unwrap_or_else(|| {
            graph.vertices.push(Vertex {
                id: id.to_string(),
                label: id.to_string(),
                shape: Shape::Box,
            });
            graph.vertices.len() - 1
        });
    if let Some((label, shape)) = written {
        graph.vertices[index].label = label;
        graph.vertices[index].shape = shape;
    }
    Some((index, rest))
}

/// The label up to `close`, which quotes allow to hold any character.
fn read_label<'a>(inside: &'a str, close: &str) -> Option<(String, &'a str)> {
    if let Some(quoted) = inside.trim_start().strip_prefix('"') {
        let (label, after): (&str, &str) = quoted.split_once('"')?;
        return Some((clean(label), after.trim_start().strip_prefix(close)?));
    }
    let (label, after): (&str, &str) = inside.split_once(close)?;
    Some((clean(label), after))
}

/// The label with its line breaks and without the marks of bold text.
fn clean(label: &str) -> String {
    label
        .trim()
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("**", "")
}

/// Reads a link and returns its label, whether it ends in an arrow and what follows.
fn read_link(text: &str) -> Option<(String, bool, &str)> {
    let (mark, mut rest): (&str, &str) = read_mark(text)?;
    let mut arrow: bool = mark.ends_with(['>', 'x', 'o']);
    let mut label: String = String::new();
    if matches!(mark, "--" | "==" | "-.") {
        let close: &str = if mark == "-." { ".-" } else { mark };
        let end: usize = rest.find(close)?;
        label = clean(rest[..end].trim().trim_matches('"'));
        let (second, after): (&str, &str) = read_mark(&rest[end..])?;
        arrow = second.ends_with(['>', 'x', 'o']);
        rest = after;
    }
    if let Some(piped) = rest.trim_start().strip_prefix('|') {
        let (inside, after): (&str, &str) = piped.split_once('|')?;
        label = clean(inside.trim().trim_matches('"'));
        rest = after;
    }
    Some((label, arrow, rest))
}

/// The dashes, dots and head that draw a link, and what follows them.
fn read_mark(text: &str) -> Option<(&str, &str)> {
    let starts: bool = ["--", "-.", "==", "<-", "<=", ".-"]
        .iter()
        .any(|start: &&str| text.starts_with(start));
    if !starts {
        return None;
    }
    let mut end: usize = text
        .find(|next: char| !matches!(next, '-' | '=' | '.' | '<' | '>'))
        .unwrap_or(text.len());
    let headless: bool = !text[..end].ends_with('>');
    if headless && end > 2 && text[end..].starts_with(['x', 'o']) {
        end += 1;
    }
    Some(text.split_at(end))
}
