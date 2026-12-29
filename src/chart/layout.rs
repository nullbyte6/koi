//! Places the axes, the values and the series of a chart in its drawing.

use std::fmt::Write;

use super::parse::{Data, Values};
use super::{Chart, Kind, Mark, Parameter, Series};

/// Size of the whole drawing.
const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 240.0;

/// Room around the plot for the texts of the axes.
const TOP: f64 = 8.0;
const RIGHT: f64 = 16.0;
const BOTTOM: f64 = 24.0;

/// Width given to each character of a text of an axis.
const CHARACTER: f64 = 6.5;

/// Intervals the vertical and horizontal axes are divided into, at most.
const INTERVALS: f64 = 5.0;

/// Part of the room of each label that its bars fill.
const BARS: f64 = 0.7;

/// How many times wider than most of its values the range of a function may be before the
/// values far from them are left out.
const SPREAD: f64 = 4.0;

/// Values that the plot spans and where it is in the drawing.
struct Plot {
    left: f64,
    lowest: f64,
    highest: f64,
}

impl Plot {
    /// Width of the plot.
    fn width(&self) -> f64 {
        WIDTH - self.left - RIGHT
    }

    /// Height in the drawing of a value.
    fn y(&self, value: f64) -> f64 {
        let part: f64 = (value - self.lowest) / (self.highest - self.lowest);
        HEIGHT - BOTTOM - part * (HEIGHT - TOP - BOTTOM)
    }

    /// Whether the value is inside the plot.
    fn holds(&self, value: f64) -> bool {
        value.is_finite() && value >= self.lowest && value <= self.highest
    }
}

/// The chart of the data.
pub fn arrange(data: Data) -> Chart {
    let (lowest, highest): (f64, f64) = span(&data);
    let step: f64 = nice_step(highest - lowest);
    let lowest: f64 = (lowest / step).floor() * step;
    let highest: f64 = (highest / step).ceil() * step;
    let ticks: Vec<f64> = ticks(lowest, highest, step);
    let longest: usize = ticks
        .iter()
        .map(|tick: &f64| written(*tick, step).len())
        .max()
        .unwrap_or_default();
    let plot: Plot = Plot {
        left: longest as f64 * CHARACTER + 14.0,
        lowest,
        highest,
    };

    let mut grid: String = String::new();
    let mut values: Vec<Mark> = Vec::new();
    for tick in ticks {
        let y: f64 = plot.y(tick);
        line(&mut grid, (plot.left, y), (WIDTH - RIGHT, y));
        values.push(mark(written(tick, step), plot.left - 6.0, y));
    }
    let base: f64 = plot.y(0.0_f64.clamp(lowest, highest));
    let mut axis: String = String::new();
    line(&mut axis, (plot.left, base), (WIDTH - RIGHT, base));
    line(&mut axis, (plot.left, TOP), (plot.left, HEIGHT - BOTTOM));

    let mut parameters: Vec<Parameter> = Vec::new();
    let (labels, series): (Vec<Mark>, Vec<Series>) = match data.values {
        Values::Listed { labels, series } => listed(&plot, data.kind, labels, series),
        Values::Functions {
            range,
            series,
            parameters: moved,
            reach: _,
        } => {
            parameters = moved;
            functions(&plot, range, series)
        }
    };
    Chart {
        title: data.title,
        kind: data.kind,
        width: WIDTH as f32,
        height: HEIGHT as f32,
        grid,
        axis,
        values,
        labels,
        series,
        parameters,
    }
}

/// Lowest and highest values that the vertical axis must show. Bars start at zero.
fn span(data: &Data) -> (f64, f64) {
    let mut numbers: Vec<f64> = match &data.values {
        Values::Listed { series, .. } => series
            .iter()
            .flat_map(|(_, values): &(String, Vec<f64>)| values.iter().copied())
            .collect(),
        Values::Functions { reach, .. } => reach.clone(),
    };
    numbers.sort_by(f64::total_cmp);
    let at = |part: f64| -> f64 { numbers[((numbers.len() - 1) as f64 * part) as usize] };
    let (mut lowest, mut highest): (f64, f64) = (at(0.0), at(1.0));
    if matches!(data.values, Values::Functions { .. }) {
        let (low, high): (f64, f64) = (at(0.05), at(0.95));
        if highest - lowest > (high - low) * SPREAD && high > low {
            (lowest, highest) = (low, high);
        }
    }
    if data.kind == Kind::Bars {
        (lowest, highest) = (lowest.min(0.0), highest.max(0.0));
    }
    if highest - lowest < f64::EPSILON * highest.abs().max(1.0) {
        (lowest, highest) = (lowest - 1.0, highest + 1.0);
    }
    (lowest, highest)
}

/// A round step, 1, 2 or 5 times a power of ten, that divides `span` into few intervals.
fn nice_step(span: f64) -> f64 {
    let rough: f64 = span / INTERVALS;
    let power: f64 = 10_f64.powf(rough.log10().floor());
    let factor: f64 = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .find(|factor: &f64| factor * power >= rough)
        .unwrap_or(10.0);
    factor * power
}

/// The multiples of `step` from `lowest` to `highest`.
fn ticks(lowest: f64, highest: f64, step: f64) -> Vec<f64> {
    let first: f64 = (lowest / step).ceil();
    let last: f64 = (highest / step + 1e-9).floor();
    let count: usize = (last - first).max(0.0) as usize;
    (0..=count)
        .map(|position: usize| (first + position as f64) * step)
        .collect()
}

/// The number with the decimals that the step between ticks needs.
fn written(number: f64, step: f64) -> String {
    let decimals: usize = (-step.log10().floor()).clamp(0.0, 6.0) as usize;
    format!("{number:.decimals$}")
}

/// Bars or lines of the listed values, with their labels below.
fn listed(
    plot: &Plot,
    kind: Kind,
    labels: Vec<String>,
    series: Vec<(String, Vec<f64>)>,
) -> (Vec<Mark>, Vec<Series>) {
    let slot: f64 = plot.width() / labels.len() as f64;
    let center = |position: usize| -> f64 { plot.left + slot * (position as f64 + 0.5) };
    let bar: f64 = slot * BARS / series.len() as f64;
    let base: f64 = plot.y(0.0_f64.clamp(plot.lowest, plot.highest));
    let drawn: Vec<Series> = series
        .into_iter()
        .enumerate()
        .map(|(index, (name, values)): (usize, (String, Vec<f64>))| {
            let mut path: String = String::new();
            for (position, value) in values.into_iter().enumerate() {
                let y: f64 = plot.y(value);
                match kind {
                    Kind::Bars => {
                        let left: f64 = center(position) - slot * BARS / 2.0 + bar * index as f64;
                        let right: f64 = left + bar;
                        let _ = write!(
                            path,
                            "M {left:.1} {base:.1} L {left:.1} {y:.1} L {right:.1} {y:.1} \
                             L {right:.1} {base:.1} Z "
                        );
                    }
                    Kind::Lines => {
                        let command: char = if position == 0 { 'M' } else { 'L' };
                        let _ = write!(path, "{command} {:.1} {y:.1} ", center(position));
                    }
                }
            }
            Series { name, path }
        })
        .collect();

    let longest: usize = labels
        .iter()
        .map(|label: &String| label.chars().count())
        .max()
        .unwrap_or_default();
    let every: usize = (((longest + 1) as f64 * CHARACTER / slot).ceil() as usize).max(1);
    let marks: Vec<Mark> = labels
        .into_iter()
        .enumerate()
        .step_by(every)
        .map(|(position, label): (usize, String)| {
            mark(label, center(position), HEIGHT - BOTTOM / 2.0)
        })
        .collect();
    (marks, drawn)
}

/// Lines of the functions, broken where they leave the plot, with the values of `x` below.
fn functions(
    plot: &Plot,
    range: (f64, f64),
    series: Vec<(String, Vec<(f64, f64)>)>,
) -> (Vec<Mark>, Vec<Series>) {
    let x =
        |value: f64| -> f64 { plot.left + (value - range.0) / (range.1 - range.0) * plot.width() };
    let drawn: Vec<Series> = series
        .into_iter()
        .map(|(name, points): (String, Vec<(f64, f64)>)| {
            let mut path: String = String::new();
            let mut drawing: bool = false;
            for (value, result) in points {
                if !plot.holds(result) {
                    drawing = false;
                    continue;
                }
                let command: char = if drawing { 'L' } else { 'M' };
                let _ = write!(path, "{command} {:.1} {:.1} ", x(value), plot.y(result));
                drawing = true;
            }
            Series { name, path }
        })
        .collect();
    let step: f64 = nice_step(range.1 - range.0);
    let marks: Vec<Mark> = ticks(range.0, range.1, step)
        .into_iter()
        .map(|tick: f64| mark(written(tick, step), x(tick), HEIGHT - BOTTOM / 2.0))
        .collect();
    (marks, drawn)
}

/// Adds a straight line to the path.
fn line(path: &mut String, from: (f64, f64), to: (f64, f64)) {
    let _ = write!(
        path,
        "M {:.1} {:.1} L {:.1} {:.1} ",
        from.0, from.1, to.0, to.1
    );
}

/// A text of the drawing.
fn mark(text: String, x: f64, y: f64) -> Mark {
    Mark {
        text,
        x: x as f32,
        y: y as f32,
    }
}
