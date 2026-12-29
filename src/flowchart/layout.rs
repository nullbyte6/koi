//! Places the nodes of a chart in layers that follow its links, and draws the paths that
//! join them.

use super::parse::{Edge, Graph, Vertex};
use super::{Direction, Flowchart, Link, Node, Shape};

/// Approximate width of a character of a label.
const CHARACTER: f32 = 7.4;

/// Height of a line of a label.
const LINE: f32 = 18.0;

/// Narrowest and widest a box gets.
const WIDTHS: (f32, f32) = (80.0, 220.0);

/// Room around the label of a box, across both sides.
const PADDING: f32 = 28.0;

/// Approximate width of a character of the label of a link, which is smaller.
const LINK_CHARACTER: f32 = 6.3;

/// Room that the label of a link leaves along it, across both sides, so that the line and
/// the arrow head still show.
const LINK_PADDING: f32 = 36.0;

/// Least space between one layer and the next.
const LAYER_GAP: f32 = 52.0;

/// Space between the nodes of one layer.
const NODE_GAP: f32 = 28.0;

/// How far a link that goes back swings out of the chart.
const DETOUR: f32 = 44.0;

/// Space left around the drawing.
const MARGIN: f32 = 4.0;

/// Length of an arrow head and half its width.
const HEAD: (f32, f32) = (9.0, 4.5);

/// Side of the chart across the flow: left or top before, right or bottom after.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Before,
    After,
}

impl Side {
    /// Where the side falls in a length, from its start at 0 to its end at 1.
    fn share(self) -> f32 {
        match self {
            Self::Before => 0.0,
            Self::After => 1.0,
        }
    }
}

/// A point of the drawing.
type Point = (f32, f32);

/// The chart with every node placed and every link drawn.
pub fn arrange(graph: Graph) -> Flowchart {
    let ranks: Vec<usize> = ranks(&graph);
    let layers: Vec<Vec<usize>> = layers(&graph, &ranks);
    let mut nodes: Vec<Node> = graph.vertices.iter().map(sized).collect();
    let gaps: Vec<f32> = gaps(&graph, &ranks, layers.len());
    let (mut width, mut height): (f32, f32) = place(&mut nodes, &layers, &gaps, graph.direction);
    let goes_back = |edge: &Edge| -> bool { ranks[edge.to] <= ranks[edge.from] };
    let down: bool = graph.direction == Direction::Down;
    let middle: f32 = if down { width / 2.0 } else { height / 2.0 };
    let sides: Vec<Option<Side>> = graph
        .edges
        .iter()
        .map(|edge: &Edge| {
            let from: &Node = &nodes[edge.from];
            let centre: f32 = if down {
                from.x + from.width / 2.0
            } else {
                from.y + from.height / 2.0
            };
            let side: Side = if centre < middle {
                Side::Before
            } else {
                Side::After
            };
            goes_back(edge).then_some(side)
        })
        .collect();
    let room = |side: Side| -> f32 {
        if sides.contains(&Some(side)) {
            DETOUR
        } else {
            0.0
        }
    };
    let (before, after): (f32, f32) = (room(Side::Before), room(Side::After));
    for node in &mut nodes {
        if down {
            node.x += before;
        } else {
            node.y += before;
        }
    }
    if down {
        width += before + after;
    } else {
        height += before + after;
    }
    let links: Vec<Link> = graph
        .edges
        .iter()
        .zip(sides)
        .filter(|(edge, _): &(&Edge, Option<Side>)| edge.from != edge.to)
        .map(|(edge, side): (&Edge, Option<Side>)| {
            let ends: (&Node, &Node) = (&nodes[edge.from], &nodes[edge.to]);
            link(edge, route(ends, side, graph.direction, (width, height)))
        })
        .collect();
    Flowchart {
        width,
        height,
        nodes,
        links,
    }
}

/// The layer of every node: the longest way to it from where the chart starts, ignoring
/// the links that close a loop.
fn ranks(graph: &Graph) -> Vec<usize> {
    let count: usize = graph.vertices.len();
    let mut state: Vec<u8> = vec![0; count];
    let mut order: Vec<usize> = Vec::with_capacity(count);
    let mut looping: Vec<(usize, usize)> = Vec::new();
    for start in 0..count {
        visit(start, graph, &mut state, &mut order, &mut looping);
    }
    let mut ranks: Vec<usize> = vec![0; count];
    for from in order.into_iter().rev() {
        for edge in graph.edges.iter().filter(|edge: &&Edge| edge.from == from) {
            if !looping.contains(&(edge.from, edge.to)) {
                ranks[edge.to] = ranks[edge.to].max(ranks[from] + 1);
            }
        }
    }
    ranks
}

/// Walks the links from a node, listing each node after all that it leads to and noting
/// the links that return to a node of the way. A state of 1 is on the way, 2 is done.
fn visit(
    node: usize,
    graph: &Graph,
    state: &mut [u8],
    order: &mut Vec<usize>,
    looping: &mut Vec<(usize, usize)>,
) {
    if state[node] != 0 {
        return;
    }
    state[node] = 1;
    for edge in graph.edges.iter().filter(|edge: &&Edge| edge.from == node) {
        if state[edge.to] == 1 {
            looping.push((edge.from, edge.to));
        } else {
            visit(edge.to, graph, state, order, looping);
        }
    }
    state[node] = 2;
    order.push(node);
}

/// The nodes of each layer, ordered to stay close to the ones that lead to them.
fn layers(graph: &Graph, ranks: &[usize]) -> Vec<Vec<usize>> {
    let depth: usize = ranks.iter().max().map_or(0, |last: &usize| last + 1);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); depth];
    for (node, rank) in ranks.iter().enumerate() {
        layers[*rank].push(node);
    }
    for layer in 1..depth {
        let above: Vec<usize> = layers[layer - 1].clone();
        let pull = |node: usize| -> f32 {
            let places: Vec<usize> = graph
                .edges
                .iter()
                .filter(|edge: &&Edge| edge.to == node)
                .filter_map(|edge: &Edge| above.iter().position(|one: &usize| *one == edge.from))
                .collect();
            places.iter().sum::<usize>() as f32 / places.len().max(1) as f32
        };
        layers[layer]
            .sort_by(|first: &usize, second: &usize| pull(*first).total_cmp(&pull(*second)));
    }
    layers
}

/// A node with the size that its label needs, still without a place.
fn sized(vertex: &Vertex) -> Node {
    let longest: usize = vertex
        .label
        .lines()
        .map(|line: &str| line.chars().count())
        .max()
        .unwrap_or_default();
    let mut width: f32 = (longest as f32 * CHARACTER + PADDING).clamp(WIDTHS.0, WIDTHS.1);
    let lines: f32 = vertex
        .label
        .lines()
        .map(|line: &str| (line.chars().count() as f32 * CHARACTER / (width - PADDING)).ceil())
        .sum::<f32>()
        .max(1.0);
    let mut height: f32 = lines * LINE + 18.0;
    match vertex.shape {
        Shape::Decision => {
            width = width * 1.35 + 16.0;
            height *= 1.6;
        }
        Shape::Circle => {
            width = width.max(height);
            height = width;
        }
        Shape::Box | Shape::Rounded => {}
    }
    Node {
        label: vertex.label.clone(),
        shape: vertex.shape,
        x: 0.0,
        y: 0.0,
        width,
        height,
        outline: outline(vertex.shape, width, height),
    }
}

/// The path of the diamond of a decision.
fn outline(shape: Shape, width: f32, height: f32) -> String {
    if shape != Shape::Decision {
        return String::new();
    }
    let (middle, centre): (f32, f32) = (width / 2.0, height / 2.0);
    format!(
        "M {middle} 1 L {} {centre} L {middle} {} L 1 {centre} Z",
        width - 1.0,
        height - 1.0
    )
}

/// The space after each layer. A chart that flows to the right widens it to fit the labels
/// of the links that cross it, which lie along the flow.
fn gaps(graph: &Graph, ranks: &[usize], depth: usize) -> Vec<f32> {
    let mut gaps: Vec<f32> = vec![LAYER_GAP; depth];
    if graph.direction == Direction::Down {
        return gaps;
    }
    for edge in &graph.edges {
        if ranks[edge.to] == ranks[edge.from] + 1 && !edge.label.is_empty() {
            let needed: f32 = edge.label.chars().count() as f32 * LINK_CHARACTER + LINK_PADDING;
            gaps[ranks[edge.from]] = gaps[ranks[edge.from]].max(needed);
        }
    }
    gaps
}

/// Puts each layer one after another along the flow, `gaps` apart and centred across it,
/// and returns the size of the drawing.
fn place(
    nodes: &mut [Node],
    layers: &[Vec<usize>],
    gaps: &[f32],
    direction: Direction,
) -> (f32, f32) {
    let down: bool = direction == Direction::Down;
    let along = |node: &Node| -> f32 { if down { node.height } else { node.width } };
    let across = |node: &Node| -> f32 { if down { node.width } else { node.height } };
    let lengths: Vec<f32> = layers
        .iter()
        .map(|layer: &Vec<usize>| {
            let gaps: f32 = NODE_GAP * layer.len().saturating_sub(1) as f32;
            layer
                .iter()
                .map(|node: &usize| across(&nodes[*node]))
                .sum::<f32>()
                + gaps
        })
        .collect();
    let breadth: f32 = lengths.iter().copied().fold(0.0, f32::max);
    let mut offset: f32 = MARGIN;
    for ((layer, length), gap) in layers.iter().zip(&lengths).zip(gaps) {
        let thickness: f32 = layer
            .iter()
            .map(|node: &usize| along(&nodes[*node]))
            .fold(0.0, f32::max);
        let mut position: f32 = MARGIN + (breadth - length) / 2.0;
        for index in layer {
            let node: &mut Node = &mut nodes[*index];
            let inset: f32 = offset + (thickness - along(node)) / 2.0;
            (node.x, node.y) = if down {
                (position, inset)
            } else {
                (inset, position)
            };
            position += across(node) + NODE_GAP;
        }
        offset += thickness + gap;
    }
    let depth: f32 = offset - gaps.last().copied().unwrap_or_default() + MARGIN;
    let breadth: f32 = breadth + 2.0 * MARGIN;
    if down {
        (breadth, depth)
    } else {
        (depth, breadth)
    }
}

/// The start, the two control points and the end of the curve between two nodes. A link
/// that goes back runs along the `side` of the chart that is closer to where it leaves.
fn route(
    (from, to): (&Node, &Node),
    side: Option<Side>,
    direction: Direction,
    (width, height): (f32, f32),
) -> [Point; 4] {
    match (direction, side) {
        (Direction::Down, None) => {
            let start: Point = (from.x + from.width / 2.0, from.y + from.height);
            let end: Point = (to.x + to.width / 2.0, to.y);
            let middle: f32 = (start.1 + end.1) / 2.0;
            [start, (start.0, middle), (end.0, middle), end]
        }
        (Direction::Right, None) => {
            let start: Point = (from.x + from.width, from.y + from.height / 2.0);
            let end: Point = (to.x, to.y + to.height / 2.0);
            let middle: f32 = (start.0 + end.0) / 2.0;
            [start, (middle, start.1), (middle, end.1), end]
        }
        (Direction::Down, Some(side)) => {
            let edge = |node: &Node| -> f32 { node.x + side.share() * node.width };
            let start: Point = (edge(from), from.y + from.height / 2.0);
            let end: Point = (edge(to), to.y + to.height / 2.0);
            let rail: f32 = MARGIN + side.share() * (width - 2.0 * MARGIN);
            [start, (rail, start.1), (rail, end.1), end]
        }
        (Direction::Right, Some(side)) => {
            let edge = |node: &Node| -> f32 { node.y + side.share() * node.height };
            let start: Point = (from.x + from.width / 2.0, edge(from));
            let end: Point = (to.x + to.width / 2.0, edge(to));
            let rail: f32 = MARGIN + side.share() * (height - 2.0 * MARGIN);
            [start, (start.0, rail), (end.0, rail), end]
        }
    }
}

/// The paths of a link along its curve, with its label half way.
fn link(edge: &Edge, [start, first, second, end]: [Point; 4]) -> Link {
    let line: String = format!(
        "M {} {} C {} {} {} {} {} {}",
        start.0, start.1, first.0, first.1, second.0, second.1, end.0, end.1
    );
    let middle = |a: f32, b: f32, c: f32, d: f32| -> f32 { (a + 3.0 * b + 3.0 * c + d) / 8.0 };
    Link {
        line,
        head: if edge.arrow {
            head(second, end)
        } else {
            String::new()
        },
        label: edge.label.clone(),
        label_x: middle(start.0, first.0, second.0, end.0),
        label_y: middle(start.1, first.1, second.1, end.1),
    }
}

/// The triangle of an arrow that arrives at `tip` coming from `behind`.
fn head(behind: Point, tip: Point) -> String {
    let (across, down): (f32, f32) = (tip.0 - behind.0, tip.1 - behind.1);
    let length: f32 = across.hypot(down).max(f32::EPSILON);
    let (across, down): (f32, f32) = (across / length, down / length);
    let base: Point = (tip.0 - across * HEAD.0, tip.1 - down * HEAD.0);
    format!(
        "M {} {} L {} {} L {} {} Z",
        tip.0,
        tip.1,
        base.0 - down * HEAD.1,
        base.1 + across * HEAD.1,
        base.0 + down * HEAD.1,
        base.1 - across * HEAD.1
    )
}
