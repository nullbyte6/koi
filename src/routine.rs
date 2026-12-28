//! Routines: requests that Koi carries out by itself at a time of the chosen days.

use serde::{Deserialize, Serialize};

/// Days of the week as bits, from Monday in the lowest one to Sunday.
pub const EVERY_DAY: u8 = 0b111_1111;

/// Monday to Friday.
const WEEKDAYS: u8 = 0b001_1111;

/// Saturday and Sunday.
const WEEKEND: u8 = 0b110_0000;

/// Short names of the days, in the order of their bits.
const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// One routine. `time` is written as `HH:MM` and `next_run` as `YYYY-MM-DD HH:MM`,
/// both in local time.
#[derive(Clone, Serialize, Deserialize)]
pub struct Routine {
    pub id: i64,
    pub prompt: String,
    pub time: String,
    pub days: u8,
    pub next_run: String,
    pub enabled: bool,
}

/// Reads a time written as `H:MM` or `HH:MM` and returns it as `HH:MM`.
pub fn parse_time(text: &str) -> Result<String, String> {
    let invalid = || format!("'{text}' is not a time written as HH:MM");
    let (hour, minute): (&str, &str) = text.trim().split_once(':').ok_or_else(invalid)?;
    let hour: u8 = hour
        .parse()
        .map_err(|_: std::num::ParseIntError| invalid())?;
    if minute.len() != 2 || hour > 23 {
        return Err(invalid());
    }
    let minute: u8 = minute
        .parse()
        .map_err(|_: std::num::ParseIntError| invalid())?;
    if minute > 59 {
        return Err(invalid());
    }
    Ok(format!("{hour:02}:{minute:02}"))
}

/// Reads `daily`, `weekdays`, `weekends` or a list of days such as `mon,fri`.
pub fn parse_days(text: &str) -> Result<u8, String> {
    let wanted: String = text.trim().to_lowercase();
    match wanted.as_str() {
        "" | "daily" => return Ok(EVERY_DAY),
        "weekdays" => return Ok(WEEKDAYS),
        "weekends" => return Ok(WEEKEND),
        _ => {}
    }
    wanted
        .split(',')
        .map(str::trim)
        .filter(|day: &&str| !day.is_empty())
        .try_fold(0, |days: u8, day: &str| {
            DAY_NAMES
                .iter()
                .position(|name: &&str| day.starts_with(name))
                .map(|bit: usize| days | (1 << bit))
                .ok_or_else(|| format!("unknown day: {day}"))
        })
}

/// The days as a person reads them.
pub fn describe_days(days: u8) -> String {
    match days {
        EVERY_DAY => "every day".to_string(),
        WEEKDAYS => "Monday to Friday".to_string(),
        WEEKEND => "weekends".to_string(),
        _ => DAY_NAMES
            .iter()
            .enumerate()
            .filter(|(bit, _): &(usize, &&str)| days & (1 << bit) != 0)
            .map(|(_, name): (usize, &&str)| *name)
            .collect::<Vec<&str>>()
            .join(", "),
    }
}
