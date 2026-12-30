//! Reads the forms that a reply writes in a `widget` block: controls that the user moves and
//! results computed from them.
//!
//! A block holds one part per line: `title: …`, `name: slider 0..10 = 5`,
//! `name: check Label` or `check: Label` for a checkbox, `checked` instead of `check` for
//! one that starts checked, `Label = formula` for a result over
//! the names of the controls, and `button: Label` for a button that sends a message.

use crate::chart::expression::Expression;
use crate::translation::is_keyword;

/// Most controls of a form.
const INPUTS: usize = 10;

/// Most results of a form.
const RESULTS: usize = 4;

/// Narrowest range of a slider with whole ends that moves in whole steps.
const WHOLE_SPAN: f64 = 5.0;

/// Positions of a slider that does not move in whole steps.
const STEPS: f64 = 100.0;

/// What the user does with a control.
#[derive(Clone, Copy)]
pub enum Control {
    Slider { from: f64, to: f64, step: f64 },
    Check,
}

/// A control, its value and that value as written. A checkbox is 1 when checked, else 0.
pub struct Input {
    pub name: String,
    pub label: String,
    pub control: Control,
    pub value: f64,
    pub shown: String,
}

/// A computed value and its label.
pub struct Output {
    pub label: String,
    pub shown: String,
}

/// A form ready to be drawn. An empty `button` means none.
#[derive(Default)]
pub struct Form {
    pub title: String,
    pub inputs: Vec<Input>,
    pub results: Vec<Output>,
    pub button: String,
}

impl Form {
    /// The message that the button sends: its label and the values of the controls.
    pub fn message(&self) -> Option<String> {
        if self.button.is_empty() {
            return None;
        }
        let values: Vec<String> = self
            .inputs
            .iter()
            .map(|input: &Input| match input.control {
                Control::Slider { .. } => format!("{}: {}", input.label, input.shown),
                Control::Check => {
                    let mark: &str = if input.value == 0.0 { "✗" } else { "✓" };
                    format!("{mark} {}", input.label)
                }
            })
            .collect();
        if values.is_empty() {
            Some(self.button.clone())
        } else {
            Some(format!("{} ({})", self.button, values.join(", ")))
        }
    }
}

/// The form that `code` describes, or none if some line of it cannot be understood. `chosen`
/// holds the values of the first controls, in the order they are written; the others start
/// at their own.
pub fn read(code: &str, chosen: &[f64]) -> Option<Form> {
    let mut form: Form = Form::default();
    let mut formulas: Vec<(&str, &str)> = Vec::new();
    for line in code.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let given: Option<f64> = chosen.get(form.inputs.len()).copied();
        if let Some((key, value)) = line.split_once(':') {
            let (key, value): (&str, &str) = (key.trim(), value.trim());
            match key.to_lowercase().as_str() {
                key if is_keyword("title", key) => form.title = value.to_string(),
                key if is_keyword("button", key) => form.button = button_label(value)?,
                key if is_keyword("check", key) => {
                    let name: String = format!("check{}", form.inputs.len() + 1);
                    form.inputs.push(checkbox(name, value, false, given));
                }
                key if is_keyword("checked", key) => {
                    let name: String = format!("check{}", form.inputs.len() + 1);
                    form.inputs.push(checkbox(name, value, true, given));
                }
                _ => form.inputs.push(control(key, value, given)?),
            }
            continue;
        }
        let (label, formula): (&str, &str) = line.split_once('=')?;
        formulas.push((label.trim(), formula));
    }
    form.results = results(&form.inputs, formulas)?;
    let usable: bool = !form.inputs.is_empty() || !form.button.is_empty();
    let fits: bool = form.inputs.len() <= INPUTS && form.results.len() <= RESULTS;
    (usable && fits).then_some(form)
}

/// The label of a button, which cannot call a command of the user as `/name` would.
fn button_label(value: &str) -> Option<String> {
    (!value.is_empty() && !value.starts_with('/')).then(|| value.to_string())
}

/// The control that a line such as `people: slider 1..10 = 4` describes.
fn control(name: &str, description: &str, given: Option<f64>) -> Option<Input> {
    let name: String = name.to_lowercase();
    let starts_well: bool = name.starts_with(char::is_alphabetic);
    let is_word: bool = name
        .chars()
        .all(|next: char| next.is_alphanumeric() || next == '_');
    if !starts_well || !is_word {
        return None;
    }
    let (kind, rest): (&str, &str) = description.split_once(' ')?;
    match kind.to_lowercase().as_str() {
        "slider" => slider(name, rest, given),
        "check" => Some(checkbox(name, rest.trim(), false, given)),
        "checked" => Some(checkbox(name, rest.trim(), true, given)),
        _ => None,
    }
}

/// A checkbox, which is `checked` at the start unless another value was chosen.
fn checkbox(name: String, label: &str, checked: bool, given: Option<f64>) -> Input {
    let value: f64 = if given.map_or(checked, |value: f64| value != 0.0) {
        1.0
    } else {
        0.0
    };
    Input {
        name,
        label: label.to_string(),
        control: Control::Check,
        value,
        shown: written(value),
    }
}

/// A slider over the range of `from..to`, maybe followed by `= start`. It starts halfway
/// without one.
fn slider(name: String, description: &str, given: Option<f64>) -> Option<Input> {
    let (range, start): (&str, Option<&str>) = match description.split_once('=') {
        Some((range, start)) => (range, Some(start)),
        None => (description, None),
    };
    let (from, to): (&str, &str) = range.split_once("..")?;
    let from: f64 = number(from)?;
    let to: f64 = number(to)?;
    if from >= to {
        return None;
    }
    let start: f64 = match start {
        Some(start) => number(start)?,
        None => (from + to) / 2.0,
    };
    let whole: bool = [from, to, start]
        .iter()
        .all(|value: &f64| value.fract() == 0.0);
    let step: f64 = if whole && to - from >= WHOLE_SPAN {
        1.0
    } else {
        (to - from) / STEPS
    };
    let value: f64 = match given {
        Some(given) => (from + ((given - from) / step).round() * step).clamp(from, to),
        None => start.clamp(from, to),
    };
    Some(Input {
        label: capitalized(&name.replace('_', " ")),
        name,
        control: Control::Slider { from, to, step },
        value,
        shown: written(value),
    })
}

/// The finite number that the text writes.
fn number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|number: &f64| number.is_finite())
}

/// Each formula computed with the values of the controls and of the results above it, which
/// it calls by their label without spaces.
fn results(inputs: &[Input], formulas: Vec<(&str, &str)>) -> Option<Vec<Output>> {
    let mut names: Vec<String> = inputs
        .iter()
        .map(|input: &Input| input.name.clone())
        .collect();
    let mut values: Vec<f64> = inputs.iter().map(|input: &Input| input.value).collect();
    formulas
        .into_iter()
        .map(|(label, formula): (&str, &str)| {
            let expression: Expression = Expression::parse_named(formula, &names)?;
            let value: f64 = expression.at(0.0, &values);
            names.push(label.to_lowercase().split_whitespace().collect());
            values.push(value);
            (!label.is_empty()).then(|| Output {
                label: label.to_string(),
                shown: written(value),
            })
        })
        .collect()
}

/// The number with at most two decimals, four if it is smaller than one, or a dash if it has
/// no value.
fn written(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    let decimals: usize = if value.abs() < 1.0 { 4 } else { 2 };
    let text: String = format!("{value:.decimals$}");
    let trimmed: &str = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" { "0" } else { trimmed }.to_string()
}

/// The text with its first letter in upper case.
fn capitalized(text: &str) -> String {
    let mut characters: std::str::Chars<'_> = text.chars();
    characters.next().map_or_else(String::new, |first: char| {
        first.to_uppercase().chain(characters).collect()
    })
}
