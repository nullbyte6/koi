//! Turns the lines of a `chart` block into the data to draw.

use super::expression::Expression;
use super::{Kind, Parameter};
use crate::translation::is_keyword;

/// Most series or functions a chart tells apart, one for each color.
const SERIES: usize = 3;

/// Most values in a series.
const VALUES: usize = 60;

/// Points at which a function is computed.
const SAMPLES: usize = 200;

/// Range of `x` of the functions when the block gives none.
const DEFAULT_RANGE: (f64, f64) = (-10.0, 10.0);

/// Most parameters the functions of a chart may have.
const PARAMETERS: usize = 3;

/// Values of each parameter at which the functions are tried to decide how far they reach.
const TRIES: usize = 5;

/// Range of a parameter that a formula uses and the block gives no range.
const PARAMETER_RANGE: (f64, f64) = (-3.0, 3.0);

/// Range of the time when the block gives none: a full turn of a wave.
const TIME_RANGE: (f64, f64) = (0.0, std::f64::consts::TAU);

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
        parameters: Vec<Parameter>,
        reach: Vec<f64>,
    },
}

/// The data of a block, or none if some line of it cannot be understood.
pub fn data(code: &str, chosen: &[f64]) -> Option<Data> {
    let mut title: String = String::new();
    let mut kind: Option<Kind> = None;
    let mut labels: Vec<String> = Vec::new();
    let mut range: Option<(f64, f64)> = None;
    let mut ranged: bool = false;
    let mut listed: Vec<(String, Vec<f64>)> = Vec::new();
    let mut formulas: Vec<(&str, &str)> = Vec::new();
    let mut parameters: Vec<Parameter> = Vec::new();
    for line in code.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, formula)) = line.split_once('=') {
            if !is_function_name(name.trim()) {
                return None;
            }
            let (line, formula): (&str, &str) = without_note(line, formula);
            if !formulas
                .iter()
                .any(|(_, known): &(&str, &str)| *known == formula)
            {
                formulas.push((line, formula));
            }
            continue;
        }
        let (key, value): (&str, &str) = line.split_once(':')?;
        let (key, value): (&str, &str) = (key.trim(), value.trim());
        match key.to_lowercase().as_str() {
            key if is_keyword("type", key) => kind = Some(kind_named(value)?),
            key if is_keyword("title", key) => title = unquoted(value).to_string(),
            key if is_keyword("labels", key) => labels = items(value).map(str::to_string).collect(),
            "x" if value.contains("..") => range = Some(range_of(value)?),
            "x" => labels = items(value).map(str::to_string).collect(),
            name if is_parameter_name(name) && value.contains("..") => {
                let given: Option<f64> = chosen.get(parameters.len()).copied();
                parameters.push(parameter(name, range_of(value)?, given));
            }
            _ if !value.chars().any(|letter: char| letter.is_ascii_digit()) => {}
            _ => {
                ranged = ranged || value.contains("..");
                listed.push(series_of(line)?);
            }
        }
    }
    let mut names: Vec<String> = parameters
        .iter()
        .map(|parameter: &Parameter| parameter.name.clone())
        .collect();
    let functions: Vec<(String, Expression)> = formulas
        .into_iter()
        .map(|(line, formula): (&str, &str)| {
            Some((line.to_string(), Expression::parse(formula, &mut names)?))
        })
        .collect::<Option<Vec<(String, Expression)>>>()?;
    for name in names.iter().skip(parameters.len()) {
        let range: (f64, f64) = if name == "t" {
            TIME_RANGE
        } else {
            PARAMETER_RANGE
        };
        let given: Option<f64> = chosen.get(parameters.len()).copied();
        parameters.push(parameter(name, range, given));
    }
    let values: Values = match (listed.is_empty(), functions.is_empty()) {
        (false, true) if parameters.is_empty() => {
            if let Some((from, to)) = range.filter(|_| ranged && labels.is_empty()) {
                labels = vec![from.to_string(), to.to_string()];
            }
            listed_values(labels, listed)?
        }
        (true, false) => function_values(range.unwrap_or(DEFAULT_RANGE), functions, parameters)?,
        _ => return None,
    };
    let kind: Kind = match &values {
        Values::Listed { .. } if ranged => kind.unwrap_or(Kind::Lines),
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

/// The line and its formula without a note such as `, a=1`, which some models add.
fn without_note<'a>(line: &'a str, formula: &'a str) -> (&'a str, &'a str) {
    match formula.split_once(',') {
        Some((kept, note)) if note.contains('=') => {
            let dropped: usize = formula.len() - kept.len();
            (line[..line.len() - dropped].trim(), kept.trim())
        }
        _ => (line, formula.trim()),
    }
}

/// Whether the name is a letter that a formula does not already use.
fn is_parameter_name(name: &str) -> bool {
    name.len() == 1
        && name.chars().all(|letter: char| letter.is_ascii_lowercase())
        && !["x", "y", "e"].contains(&name)
}

/// A parameter at the `given` value. Without one, time starts at the beginning and any
/// other at 1, or halfway if its range leaves 1 out.
fn parameter(name: &str, (from, to): (f64, f64), given: Option<f64>) -> Parameter {
    let start: f64 = if name == "t" {
        from
    } else if (from..=to).contains(&1.0) {
        1.0
    } else {
        (from + to) / 2.0
    };
    Parameter {
        name: name.to_string(),
        from,
        to,
        value: given.map_or(start, |value: f64| value.clamp(from, to)),
    }
}

/// The kind of chart that the block asks for.
fn kind_named(name: &str) -> Option<Kind> {
    match name.to_lowercase().as_str() {
        name if is_keyword("bar|bars", name) => Some(Kind::Bars),
        name if is_keyword("line|lines|function", name) => Some(Kind::Lines),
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
/// `name:` or `series:`, which is left out. Some give only where a series starts and ends,
/// as `Sales: 1..9`.
fn series_of(line: &str) -> Option<(String, Vec<f64>)> {
    let (name, values): (&str, &str) = line.rsplit_once(':')?;
    let name: &str = match name.split_once(':') {
        Some(("name" | "series", rest)) => rest,
        _ => name,
    };
    let numbers: Vec<f64> = match values.split_once("..") {
        Some((start, end)) => numbers(&format!("{start},{end}"))?,
        None => numbers(values)?,
    };
    Some((unquoted(name).to_string(), numbers))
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

/// The points of each function over the range, with the parameters at their values.
fn function_values(
    range: (f64, f64),
    functions: Vec<(String, Expression)>,
    parameters: Vec<Parameter>,
) -> Option<Values> {
    if functions.len() > SERIES || parameters.len() > PARAMETERS {
        return None;
    }
    let current: Vec<f64> = parameters
        .iter()
        .map(|parameter: &Parameter| parameter.value)
        .collect();
    let reach: Vec<f64> = tried(&parameters)
        .iter()
        .flat_map(|values: &Vec<f64>| {
            functions
                .iter()
                .flat_map(move |(_, expression): &(String, Expression)| {
                    points(expression, range, values)
                })
        })
        .map(|(_, y): (f64, f64)| y)
        .filter(|y: &f64| y.is_finite())
        .collect();
    let series: Vec<(String, Vec<(f64, f64)>)> = functions
        .into_iter()
        .map(|(name, expression): (String, Expression)| {
            (name, points(&expression, range, &current))
        })
        .collect();
    (!reach.is_empty()).then_some(Values::Functions {
        range,
        series,
        parameters,
        reach,
    })
}

/// Every combination of a few values of each parameter, from one end of it to the other.
fn tried(parameters: &[Parameter]) -> Vec<Vec<f64>> {
    parameters.iter().fold(
        vec![Vec::new()],
        |combinations: Vec<Vec<f64>>, parameter: &Parameter| {
            let step: f64 = (parameter.to - parameter.from) / (TRIES - 1) as f64;
            combinations
                .iter()
                .flat_map(|combination: &Vec<f64>| {
                    (0..TRIES).map(move |position: usize| {
                        let mut longer: Vec<f64> = combination.clone();
                        longer.push(parameter.from + step * position as f64);
                        longer
                    })
                })
                .collect()
        },
    )
}

/// The function computed along the range.
fn points(expression: &Expression, range: (f64, f64), parameters: &[f64]) -> Vec<(f64, f64)> {
    let step: f64 = (range.1 - range.0) / (SAMPLES - 1) as f64;
    (0..SAMPLES)
        .map(|sample: usize| {
            let x: f64 = range.0 + step * sample as f64;
            (x, expression.at(x, parameters))
        })
        .collect()
}
