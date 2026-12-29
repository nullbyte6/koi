//! Turns the lines of a `chart` block into the data to draw.

use super::Kind;
use super::expression::Expression;

/// Most series or functions a chart tells apart, one for each color.
const SERIES: usize = 3;

/// Most values in a series.
const VALUES: usize = 60;

/// Points at which a function is computed.
const SAMPLES: usize = 200;

/// Range of `x` of the functions when the block gives none.
const DEFAULT_RANGE: (f64, f64) = (-10.0, 10.0);

/// Data of a chart.
pub struct Data {
    pub title: String,
    pub kind: Kind,
    pub values: Values,
}

/// What a chart shows.
pub enum Values {
    Listed {
        labels: Vec<String>,
        series: Vec<(String, Vec<f64>)>,
    },
    Functions {
        range: (f64, f64),
        series: Vec<(String, Vec<(f64, f64)>)>,
    },
}

/// The data of a block, or none if some line of it cannot be understood.
pub fn data(code: &str) -> Option<Data> {
    let mut title: String = String::new();
    let mut kind: Option<Kind> = None;
    let mut labels: Vec<String> = Vec::new();
    let mut range: (f64, f64) = DEFAULT_RANGE;
    let mut listed: Vec<(String, Vec<f64>)> = Vec::new();
    let mut functions: Vec<(String, Expression)> = Vec::new();
    for line in code.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, formula)) = line.split_once('=') {
            if !is_function_name(name.trim()) {
                return None;
            }
            functions.push((line.to_string(), Expression::parse(formula)?));
            continue;
        }
        let (key, value): (&str, &str) = line.split_once(':')?;
        let (key, value): (&str, &str) = (key.trim(), value.trim());
        match key.to_lowercase().as_str() {
            "type" | "tipo" => kind = Some(kind_named(value)?),
            "title" | "título" | "titulo" => title = unquoted(value).to_string(),
            "labels" | "etiquetas" => labels = items(value).map(str::to_string).collect(),
            "x" if value.contains("..") => range = range_of(value)?,
            "x" => labels = items(value).map(str::to_string).collect(),
            _ => listed.push(series_of(line)?),
        }
    }
    let values: Values = match (listed.is_empty(), functions.is_empty()) {
        (false, true) => listed_values(labels, listed)?,
        (true, false) => function_values(range, functions)?,
        _ => return None,
    };
    let kind: Kind = match &values {
        Values::Listed { .. } => kind.unwrap_or(Kind::Bars),
        Values::Functions { .. } => Kind::Lines,
    };
    Some(Data {
        title,
        kind,
        values,
    })
}

/// Whether the left side of an equation names a function of `x`, as `y` or `f(x)` do.
fn is_function_name(name: &str) -> bool {
    let name: &str = name.strip_suffix("(x)").unwrap_or(name);
    !name.is_empty() && name.chars().all(char::is_alphabetic)
}

/// The kind of chart that the block asks for.
fn kind_named(name: &str) -> Option<Kind> {
    match name.to_lowercase().as_str() {
        "bar" | "bars" | "barras" => Some(Kind::Bars),
        "line" | "lines" | "líneas" | "lineas" | "function" => Some(Kind::Lines),
        _ => None,
    }
}

/// The text without the quotes around it.
fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(['"', '\''])
}

/// The parts of a list separated by commas, with or without brackets around it.
fn items(list: &str) -> impl Iterator<Item = &str> {
    list.trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(unquoted)
}

/// The numbers of a list.
fn numbers(list: &str) -> Option<Vec<f64>> {
    items(list)
        .map(|item: &str| {
            item.parse::<f64>()
                .ok()
                .filter(|number: &f64| number.is_finite())
        })
        .collect()
}

/// The range that `from..to` writes.
fn range_of(text: &str) -> Option<(f64, f64)> {
    let (from, to): (&str, &str) = text.split_once("..")?;
    let from: f64 = from.trim().parse().ok()?;
    let to: f64 = to.trim().parse().ok()?;
    (from.is_finite() && to.is_finite() && from < to).then_some((from, to))
}

/// The name and numbers of a line such as `Sales: 1, 2`. Models often write it after a
/// `name:` or `series:`, which is left out.
fn series_of(line: &str) -> Option<(String, Vec<f64>)> {
    let (name, values): (&str, &str) = line.rsplit_once(':')?;
    let name: &str = match name.split_once(':') {
        Some(("name" | "series", rest)) => rest,
        _ => name,
    };
    Some((unquoted(name).to_string(), numbers(values)?))
}

/// The series of numbers, all of the same length, with one label for each position.
fn listed_values(mut labels: Vec<String>, series: Vec<(String, Vec<f64>)>) -> Option<Values> {
    let count: usize = series.first()?.1.len();
    let same: bool = series
        .iter()
        .all(|(_, values): &(String, Vec<f64>)| values.len() == count);
    if labels.is_empty() {
        labels = (1..=count)
            .map(|position: usize| position.to_string())
            .collect();
    }
    let fits: bool = series.len() <= SERIES && count <= VALUES && labels.len() == count;
    (same && fits).then_some(Values::Listed { labels, series })
}

/// The points of each function over the range.
fn function_values(range: (f64, f64), functions: Vec<(String, Expression)>) -> Option<Values> {
    if functions.len() > SERIES {
        return None;
    }
    let step: f64 = (range.1 - range.0) / (SAMPLES - 1) as f64;
    let series: Vec<(String, Vec<(f64, f64)>)> = functions
        .into_iter()
        .map(|(name, expression): (String, Expression)| {
            let points: Vec<(f64, f64)> = (0..SAMPLES)
                .map(|sample: usize| {
                    let x: f64 = range.0 + step * sample as f64;
                    (x, expression.at(x))
                })
                .collect();
            (name, points)
        })
        .collect();
    let drawable: bool = series
        .iter()
        .flat_map(|(_, points): &(String, Vec<(f64, f64)>)| points)
        .any(|(_, y): &(f64, f64)| y.is_finite());
    drawable.then_some(Values::Functions { range, series })
}
