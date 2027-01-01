//! Calendar days and events, with the days on which a repeating event happens and the
//! moments when it is announced.

use serde::{Deserialize, Serialize};

use crate::routine;

/// Time at which an event that lasts all day counts as starting, to announce it.
const ALL_DAY_START: &str = "09:00";

/// How far ahead the next announcement of an event is looked for. It covers a yearly
/// event of 29 February.
const SEARCH_DAYS: i64 = 366 * 9;

/// Longest interval at which an event repeats.
const MAX_EVERY: i64 = 99;

/// Minutes in a day.
const DAY_MINUTES: i64 = 24 * 60;

/// A day of the civil calendar, as the days elapsed since 1 January 1970.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub i64);

impl Day {
    /// The day of that year, month and day of the month, which must exist together.
    pub fn from_date(year: i64, month: i64, day: i64) -> Self {
        let year: i64 = if month <= 2 { year - 1 } else { year };
        let era: i64 = year.div_euclid(400);
        let year_of_era: i64 = year - era * 400;
        let day_of_year: i64 = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        let day_of_era: i64 = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Self(era * 146_097 + day_of_era - 719_468)
    }

    /// Year, month and day of the month.
    pub fn date(self) -> (i64, i64, i64) {
        let shifted: i64 = self.0 + 719_468;
        let era: i64 = shifted.div_euclid(146_097);
        let day_of_era: i64 = shifted - era * 146_097;
        let year_of_era: i64 =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year: i64 =
            day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month: i64 = (5 * day_of_year + 2) / 153;
        let day: i64 = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month: i64 = (shifted_month + 2) % 12 + 1;
        let year: i64 = year_of_era + era * 400 + i64::from(month <= 2);
        (year, month, day)
    }

    /// Day of the week, from 0 on Monday to 6 on Sunday.
    pub fn weekday(self) -> u8 {
        (self.0 + 3).rem_euclid(7) as u8
    }

    /// Reads the date at the start of a text written as `YYYY-MM-DD`, if it exists.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: std::str::Split<'_, char> = text.get(..10)?.split('-');
        let year: i64 = parts.next()?.parse().ok()?;
        let month: i64 = parts.next()?.parse().ok()?;
        let day: i64 = parts.next()?.parse().ok()?;
        let found: Self = Self::from_date(year, month, day);
        (found.date() == (year, month, day)).then_some(found)
    }

    /// The day written as `YYYY-MM-DD`.
    pub fn text(self) -> String {
        let (year, month, day): (i64, i64, i64) = self.date();
        format!("{year:04}-{month:02}-{day:02}")
    }
}

/// Reads a date written as `YYYY-MM-DD`, optionally followed by a time as `HH:MM`, and
/// returns it normalized.
pub fn parse_when(text: &str) -> Result<String, String> {
    let invalid = || format!("'{text}' is not a date written as YYYY-MM-DD or YYYY-MM-DD HH:MM");
    let mut words: std::str::SplitWhitespace<'_> = text.split_whitespace();
    let date: Day = words
        .next()
        .filter(|date: &&str| date.len() == 10)
        .and_then(Day::parse)
        .ok_or_else(invalid)?;
    let time: Option<&str> = words.next();
    if words.next().is_some() {
        return Err(invalid());
    }
    match time {
        Some(time) => Ok(format!("{} {}", date.text(), routine::parse_time(time)?)),
        None => Ok(date.text()),
    }
}

/// How often an event happens again.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Never,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    /// Every kind, in the order the calendar offers them.
    pub const ALL: [Self; 5] = [
        Self::Never,
        Self::Daily,
        Self::Weekly,
        Self::Monthly,
        Self::Yearly,
    ];

    /// Name by which it is stored and asked for.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }

    /// Reads a name, an empty one meaning that it does not repeat.
    pub fn parse(text: &str) -> Result<Self, String> {
        let wanted: String = text.trim().to_lowercase();
        if wanted.is_empty() {
            return Ok(Self::Never);
        }
        Self::ALL
            .into_iter()
            .find(|repeat: &Self| repeat.as_str() == wanted)
            .ok_or_else(|| format!("unknown repetition: {text}"))
    }
}

/// Something that takes place at a time. `starts` and `ends` are written as `YYYY-MM-DD`
/// for an event that lasts all day, or else as `YYYY-MM-DD HH:MM`, and are those of its
/// first occurrence. A repeating one happens again `every` so many days, weeks, months or
/// years, and a weekly one on the `days` given as bits, from Monday.
/// `alert` is how many minutes before each occurrence it is announced. No occurrence
/// starts on the `skipped` days.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Event {
    pub id: i64,
    pub title: String,
    pub place: String,
    pub starts: String,
    pub ends: String,
    pub repeat: Repeat,
    #[serde(default)]
    pub every: i64,
    pub days: u8,
    pub until: Option<String>,
    pub alert: Option<i64>,
    #[serde(default)]
    pub skipped: Vec<String>,
}

impl Event {
    /// Checks and completes an event as written. An empty end means the start, an end that
    /// is only a time belongs to the day of the start, times from midnight to 23:59 mean
    /// that it lasts all day, and a weekly event without days happens on that of its start.
    pub fn checked(mut self) -> Result<Self, String> {
        self.title = self.title.trim().to_string();
        self.place = self.place.trim().to_string();
        if self.title.is_empty() {
            return Err("Write what the event is".to_string());
        }
        self.starts = parse_when(&self.starts)?;
        self.ends = self.checked_end()?;
        if self.start_time() == Some("00:00") && self.end_time() == Some("23:59") {
            self.starts.truncate(10);
            self.ends.truncate(10);
        }
        self.until = match self.until.as_deref().map(str::trim) {
            Some(until) if !until.is_empty() && self.repeat != Repeat::Never => {
                Some(parse_when(until)?)
            }
            _ => None,
        };
        if self
            .until
            .as_ref()
            .is_some_and(|until: &String| Day::parse(until) < Day::parse(&self.starts))
        {
            return Err("The repetition ends before the event starts".to_string());
        }
        if self.repeat == Repeat::Never {
            self.every = 1;
        }
        if self.every > MAX_EVERY {
            return Err(format!("The longest interval is {MAX_EVERY}"));
        }
        self.every = self.every.max(1);
        self.days = match self.repeat {
            Repeat::Weekly if self.days == 0 => 1 << self.first_day().weekday(),
            Repeat::Weekly => self.days,
            _ => 0,
        };
        Ok(self)
    }

    /// The end of the first occurrence, normalized.
    fn checked_end(&self) -> Result<String, String> {
        let written: &str = self.ends.trim();
        let ends: String = if written.is_empty() {
            self.starts.clone()
        } else if written.len() <= "HH:MM".len() {
            parse_when(&format!("{} {written}", &self.starts[..10]))?
        } else {
            parse_when(written)?
        };
        if ends.len() != self.starts.len() {
            return Err("Give a time to both the start and the end, or to neither".to_string());
        }
        if ends < self.starts {
            return Err("The event ends before it starts".to_string());
        }
        Ok(ends)
    }

    /// Day of the first occurrence.
    pub fn first_day(&self) -> Day {
        Day::parse(&self.starts).unwrap_or(Day(0))
    }

    /// Days that an occurrence goes on after the one on which it starts.
    pub fn length(&self) -> i64 {
        Day::parse(&self.ends).map_or(0, |last: Day| last.0 - self.first_day().0)
    }

    /// Time at which each occurrence starts, unless it lasts all day.
    pub fn start_time(&self) -> Option<&str> {
        self.starts.get(11..)
    }

    /// Time at which each occurrence ends, unless it lasts all day.
    pub fn end_time(&self) -> Option<&str> {
        self.ends.get(11..)
    }

    /// Whether an occurrence starts on that day.
    pub fn starts_on(&self, day: Day) -> bool {
        let first: Day = self.first_day();
        let over: bool = self
            .until
            .as_deref()
            .and_then(Day::parse)
            .is_some_and(|last: Day| day > last);
        let skipped: bool = self
            .skipped
            .iter()
            .any(|date: &String| Day::parse(date) == Some(day));
        if day < first || over || skipped {
            return false;
        }
        let (year, month, date): (i64, i64, i64) = day.date();
        let (first_year, first_month, first_date): (i64, i64, i64) = first.date();
        let monday = |of: Day| -> i64 { of.0 - i64::from(of.weekday()) };
        let on_interval = |elapsed: i64| -> bool { elapsed % self.every.max(1) == 0 };
        match self.repeat {
            Repeat::Never => day == first,
            Repeat::Daily => on_interval(day.0 - first.0),
            Repeat::Weekly => {
                self.days & (1 << day.weekday()) != 0
                    && on_interval((monday(day) - monday(first)) / 7)
            }
            Repeat::Monthly => {
                date == first_date && on_interval((year - first_year) * 12 + month - first_month)
            }
            Repeat::Yearly => {
                (month, date) == (first_month, first_date) && on_interval(year - first_year)
            }
        }
    }

    /// Leaves out the occurrence of a repeating event that starts on `day`.
    pub fn skip(&mut self, day: Day) -> Result<(), String> {
        if self.repeat == Repeat::Never {
            return Err("The event does not repeat".to_string());
        }
        if !self.starts_on(day) {
            return Err(format!("No repetition starts on {}", day.text()));
        }
        self.skipped.push(day.text());
        Ok(())
    }

    /// Start day of the first occurrence that has not ended before `today`, if there is one.
    pub fn upcoming_from(&self, today: Day) -> Option<Day> {
        (today.0 - self.length()..today.0 + SEARCH_DAYS * self.every.max(1))
            .map(Day)
            .find(|day: &Day| self.starts_on(*day))
    }

    /// Day on which the occurrence that takes place on `day` started, if there is one.
    pub fn occurrence_on(&self, day: Day) -> Option<Day> {
        (0..=self.length())
            .map(|back: i64| Day(day.0 - back))
            .find(|start: &Day| self.starts_on(*start))
    }

    /// First moment after `now` at which the event is announced, both written as
    /// `YYYY-MM-DD HH:MM`.
    pub fn next_alert(&self, now: &str) -> Option<String> {
        self.alert?;
        let today: i64 = Day::parse(now)?.0;
        let from: i64 = today.max(self.first_day().0);
        (from..from + SEARCH_DAYS * self.every.max(1))
            .map(Day)
            .filter(|day: &Day| self.starts_on(*day))
            .map(|day: Day| self.alert_moment(day))
            .find(|moment: &String| moment.as_str() > now)
    }

    /// Start of the latest occurrence that has been announced by `now`.
    pub fn announced_start(&self, now: &str) -> String {
        let today: i64 = Day::parse(now).map_or(0, |day: Day| day.0);
        let ahead: i64 = self.alert.unwrap_or_default() / DAY_MINUTES + 1;
        (self.first_day().0..=today + ahead)
            .rev()
            .map(Day)
            .find(|day: &Day| self.starts_on(*day) && self.alert_moment(*day).as_str() <= now)
            .map_or_else(
                || self.starts.clone(),
                |day: Day| match self.start_time() {
                    Some(time) => format!("{} {time}", day.text()),
                    None => day.text(),
                },
            )
    }

    /// Moment at which the occurrence that starts on `day` is announced.
    fn alert_moment(&self, day: Day) -> String {
        let time: &str = self.start_time().unwrap_or(ALL_DAY_START);
        let (hours, minutes): (&str, &str) = time.split_once(':').unwrap_or(("0", "0"));
        let start: i64 = day.0 * DAY_MINUTES
            + hours.parse::<i64>().unwrap_or_default() * 60
            + minutes.parse::<i64>().unwrap_or_default();
        let moment: i64 = start - self.alert.unwrap_or_default();
        let of_day: i64 = moment.rem_euclid(DAY_MINUTES);
        format!(
            "{} {:02}:{:02}",
            Day(moment.div_euclid(DAY_MINUTES)).text(),
            of_day / 60,
            of_day % 60
        )
    }
}
