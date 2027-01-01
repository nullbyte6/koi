//! Calendar page of the sidebar: fills its month and lists from what is stored and saves
//! what the user writes in it.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use koi::calendar::{Day, Event, Repeat};
use koi::routine::{self, Routine};
use koi::store::{Reminder, Store, Task};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

use crate::{AgendaItem, AgendaKind, AppWindow, Calendar, CalendarDay, CalendarDraft, tasks_page};

/// Minutes before an event that each alert of the form stands for, the first being none.
const ALERTS: [Option<i64>; 5] = [None, Some(0), Some(10), Some(60), Some(24 * 60)];

/// The day chosen and a day of the month shown, both unset until the calendar is opened.
#[derive(Clone, Copy, Default)]
struct Shown {
    selected: Option<Day>,
    month: Option<Day>,
}

/// Everything that the calendar lists.
struct Entries {
    events: Vec<Event>,
    tasks: Vec<Task>,
    reminders: Vec<(Reminder, bool)>,
    routines: Vec<Routine>,
}

impl Entries {
    /// Reads them from the store.
    fn read(store: &Store) -> rusqlite::Result<Self> {
        Ok(Self {
            events: store.events()?,
            tasks: store.tasks()?,
            reminders: store.reminders()?,
            routines: store.routines()?,
        })
    }

    /// Whether the day holds an event, an open task or a pending reminder.
    fn marks(&self, day: Day) -> bool {
        self.events
            .iter()
            .any(|event: &Event| event.occurrence_on(day).is_some())
            || self
                .tasks
                .iter()
                .any(|task: &Task| !task.done && due_day(task) == Some(day))
            || self
                .reminders
                .iter()
                .any(|(reminder, delivered): &(Reminder, bool)| {
                    !delivered && Day::parse(&reminder.due_at) == Some(day)
                })
    }

    /// What happens on the day, by time. Routines are listed from today on.
    fn agenda(&self, day: Day, today: Day) -> Vec<AgendaItem> {
        let events = self.events.iter().filter_map(|event: &Event| {
            event
                .occurrence_on(day)
                .map(|start: Day| event_item(event, start, day))
        });
        let tasks = self
            .tasks
            .iter()
            .filter(|task: &&Task| due_day(task) == Some(day))
            .map(task_item);
        let reminders = self
            .reminders
            .iter()
            .filter(|(reminder, _): &&(Reminder, bool)| Day::parse(&reminder.due_at) == Some(day))
            .map(reminder_item);
        let routines = self
            .routines
            .iter()
            .filter(|routine: &&Routine| {
                day >= today
                    && routine.enabled
                    && !routine::EVENTS.contains(&routine.time.as_str())
                    && routine.days & (1 << day.weekday()) != 0
            })
            .map(routine_item);
        let mut items: Vec<AgendaItem> = events
            .chain(tasks)
            .chain(reminders)
            .chain(routines)
            .collect();
        items.sort_by(|first: &AgendaItem, second: &AgendaItem| first.time.cmp(&second.time));
        items
    }

    /// Open tasks whose date has passed.
    fn overdue(&self, today: Day) -> Vec<AgendaItem> {
        self.tasks
            .iter()
            .filter(|task: &&Task| !task.done && due_day(task).is_some_and(|due: Day| due < today))
            .map(task_item)
            .collect()
    }

    /// Tasks without a date.
    fn undated(&self) -> Vec<AgendaItem> {
        self.tasks
            .iter()
            .filter(|task: &&Task| task.due_at.is_none())
            .map(task_item)
            .collect()
    }
}

/// Day on which a task is due, if it has a date.
fn due_day(task: &Task) -> Option<Day> {
    task.due_at.as_deref().and_then(Day::parse)
}

/// An entry with only what every kind has.
fn entry(kind: AgendaKind, id: i64, title: &str) -> AgendaItem {
    AgendaItem {
        kind,
        id: i32::try_from(id).unwrap_or_default(),
        title: title.into(),
        ..Default::default()
    }
}

/// The occurrence of an event that started on `start`, as listed on `day`.
fn event_item(event: &Event, start: Day, day: Day) -> AgendaItem {
    let last: Day = Day(start.0 + event.length());
    let time: &str = match event.start_time() {
        Some(time) if start == day => time,
        _ => "",
    };
    let end: String = if last > day {
        last.text()
    } else {
        event
            .end_time()
            .filter(|end: &&str| Some(*end) != event.start_time())
            .unwrap_or_default()
            .to_string()
    };
    AgendaItem {
        time: time.into(),
        end: end.into(),
        date: start.text().into(),
        place: event.place.as_str().into(),
        repeats: event.repeat != Repeat::Never,
        ..entry(AgendaKind::Event, event.id, &event.title)
    }
}

/// A task as the calendar lists it.
fn task_item(task: &Task) -> AgendaItem {
    let due: &str = task.due_at.as_deref().unwrap_or_default();
    AgendaItem {
        time: due.get(11..).unwrap_or_default().into(),
        date: due.get(5..10).unwrap_or_default().into(),
        done: task.done,
        ..entry(AgendaKind::Task, task.id, &task.content)
    }
}

/// A reminder as the calendar lists it.
fn reminder_item((reminder, delivered): &(Reminder, bool)) -> AgendaItem {
    AgendaItem {
        time: reminder.due_at.get(11..).unwrap_or_default().into(),
        done: *delivered,
        ..entry(AgendaKind::Reminder, reminder.id, &reminder.content)
    }
}

/// A routine as the calendar lists it.
fn routine_item(routine: &Routine) -> AgendaItem {
    AgendaItem {
        time: routine.time.as_str().into(),
        repeats: true,
        ..entry(AgendaKind::Routine, routine.id, &routine.prompt)
    }
}

/// The weeks that show the month of `month`, from Monday.
fn month_grid(entries: &Entries, month: Day, selected: Day, today: Day) -> Vec<CalendarDay> {
    let (year, number, _): (i64, i64, i64) = month.date();
    let first: Day = Day::from_date(year, number, 1);
    let next: Day = Day::from_date(year + number / 12, number % 12 + 1, 1);
    let start: i64 = first.0 - i64::from(first.weekday());
    let weeks: i64 = (next.0 - start + 6) / 7;
    (start..start + weeks * 7)
        .map(|index: i64| {
            let day: Day = Day(index);
            let (_, of_month, date): (i64, i64, i64) = day.date();
            CalendarDay {
                date: day.text().into(),
                number: date as i32,
                month: of_month as i32,
                outside: of_month != number,
                today: day == today,
                selected: day == selected,
                marked: entries.marks(day),
            }
        })
        .collect()
}

/// A list of the interface.
fn model<Item: Clone + 'static>(items: Vec<Item>) -> ModelRc<Item> {
    ModelRc::new(VecModel::from(items))
}

/// Day of now, according to the store.
fn today(store: &Store) -> Day {
    store
        .time_after(0)
        .ok()
        .and_then(|now: String| Day::parse(&now))
        .unwrap_or(Day(0))
}

/// Shows the month and the lists of the chosen day.
fn show(window: &AppWindow, store: &Store, shown: Shown) {
    let entries: Entries = match Entries::read(store) {
        Ok(entries) => entries,
        Err(error) => return show_error(window, &error.to_string()),
    };
    let today: Day = today(store);
    let selected: Day = shown.selected.unwrap_or(today);
    let month: Day = shown.month.unwrap_or(selected);
    let (year, number, _): (i64, i64, i64) = month.date();
    let (_, selected_month, selected_date): (i64, i64, i64) = selected.date();
    let calendar: Calendar<'_> = window.global::<Calendar>();
    calendar.set_year(year as i32);
    calendar.set_month(number as i32);
    calendar.set_days(model(month_grid(&entries, month, selected, today)));
    calendar.set_selected_weekday(selected.weekday().into());
    calendar.set_selected_day(selected_date as i32);
    calendar.set_selected_month(selected_month as i32);
    calendar.set_selected_is_today(selected == today);
    calendar.set_overdue(model(if selected == today {
        entries.overdue(today)
    } else {
        Vec::new()
    }));
    calendar.set_agenda(model(entries.agenda(selected, today)));
    calendar.set_undated(model(entries.undated()));
}

/// Shows why a change could not be made, or clears it with an empty message.
fn show_error(window: &AppWindow, message: &str) {
    window.global::<Calendar>().set_error(message.into());
}

/// An empty form for an event of the chosen day.
fn new_draft(day: Day) -> CalendarDraft {
    let mut days: [bool; 7] = [false; 7];
    days[usize::from(day.weekday())] = true;
    CalendarDraft {
        kind: AgendaKind::Event,
        date: day.text().into(),
        days: model(days.to_vec()),
        every: "1".into(),
        alert: 2,
        ..Default::default()
    }
}

/// The form filled with a stored entry.
fn stored_draft(store: &Store, kind: AgendaKind, id: i64) -> Result<CalendarDraft, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let gone = || "It no longer exists".to_string();
    let blank: CalendarDraft = CalendarDraft {
        kind,
        id: i32::try_from(id).unwrap_or_default(),
        days: model(vec![false; 7]),
        ..Default::default()
    };
    match kind {
        AgendaKind::Event => {
            let event: Event = store.event(id).map_err(database)?.ok_or_else(gone)?;
            Ok(event_draft(&event, blank))
        }
        AgendaKind::Task => {
            let task: Task = store.task(id).map_err(database)?.ok_or_else(gone)?;
            let due: &str = task.due_at.as_deref().unwrap_or_default();
            Ok(CalendarDraft {
                title: task.content.as_str().into(),
                date: due.get(..10).unwrap_or_default().into(),
                time: due.get(11..).unwrap_or_default().into(),
                ..blank
            })
        }
        AgendaKind::Reminder => {
            let (reminder, _): (Reminder, bool) = store
                .reminders()
                .map_err(database)?
                .into_iter()
                .find(|(reminder, _): &(Reminder, bool)| reminder.id == id)
                .ok_or_else(gone)?;
            Ok(CalendarDraft {
                title: reminder.content.as_str().into(),
                date: reminder.due_at.get(..10).unwrap_or_default().into(),
                time: reminder.due_at.get(11..).unwrap_or_default().into(),
                ..blank
            })
        }
        AgendaKind::Routine => Err("Routines are edited in their page".to_string()),
    }
}

/// The form filled with a stored event.
fn event_draft(event: &Event, blank: CalendarDraft) -> CalendarDraft {
    let days: Vec<bool> = (0..7)
        .map(|bit: u8| {
            if event.repeat == Repeat::Weekly {
                event.days & (1 << bit) != 0
            } else {
                bit == event.first_day().weekday()
            }
        })
        .collect();
    let end_date: &str = match event.length() {
        0 => "",
        _ => event.ends.get(..10).unwrap_or_default(),
    };
    let repeat: usize = Repeat::ALL
        .iter()
        .position(|repeat: &Repeat| *repeat == event.repeat)
        .unwrap_or_default();
    let alert: usize = ALERTS
        .iter()
        .position(|alert: &Option<i64>| *alert == event.alert)
        .unwrap_or_default();
    CalendarDraft {
        title: event.title.as_str().into(),
        date: event.starts.get(..10).unwrap_or_default().into(),
        time: event.start_time().unwrap_or_default().into(),
        end_date: end_date.into(),
        end_time: event.end_time().unwrap_or_default().into(),
        place: event.place.as_str().into(),
        repeat: repeat as i32,
        every: event.every.max(1).to_string().into(),
        days: model(days),
        until: event.until.as_deref().unwrap_or_default().into(),
        alert: alert as i32,
        ..blank
    }
}

/// Saves what the form holds and returns its day, if it has one.
fn save(store: &Store, draft: &CalendarDraft) -> Result<Option<Day>, String> {
    let when: String = format!("{} {}", draft.date.trim(), draft.time.trim())
        .trim()
        .to_string();
    let id: i64 = draft.id.into();
    if draft.date.trim().is_empty() && !draft.time.trim().is_empty() {
        return Err("Write the date of that time".to_string());
    }
    match draft.kind {
        AgendaKind::Event => save_event(store, draft, when.clone())?,
        AgendaKind::Task => tasks_page::save(store, id, &draft.title, &when)?,
        AgendaKind::Reminder => save_reminder(store, id, &draft.title, &when)?,
        AgendaKind::Routine => return Err("Routines are edited in their page".to_string()),
    }
    Ok(Day::parse(&when))
}

/// Adds or rewrites a reminder, which needs a time that is still ahead.
fn save_reminder(store: &Store, id: i64, content: &str, when: &str) -> Result<(), String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    if content.trim().is_empty() {
        return Err("Write what to remind".to_string());
    }
    let due_at: String = store
        .future_time(when)
        .map_err(database)?
        .ok_or_else(|| "Write a future date as YYYY-MM-DD HH:MM".to_string())?;
    if id == 0 {
        store
            .add_reminder(content.trim(), &due_at)
            .map_err(database)?;
    } else {
        store
            .update_reminder(id, content.trim(), &due_at)
            .map_err(database)?;
    }
    Ok(())
}

/// Adds or rewrites an event.
fn save_event(store: &Store, draft: &CalendarDraft, starts: String) -> Result<(), String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let end_date: &str = draft.end_date.trim();
    let end_time: &str = draft.end_time.trim();
    let ends: String = if end_date.is_empty() && end_time.is_empty() {
        String::new()
    } else {
        let date: &str = if end_date.is_empty() {
            draft.date.trim()
        } else {
            end_date
        };
        let time: &str = if end_time.is_empty() {
            draft.time.trim()
        } else {
            end_time
        };
        format!("{date} {time}")
    };
    let days: u8 = draft
        .days
        .iter()
        .enumerate()
        .filter(|(_, chosen): &(usize, bool)| *chosen)
        .fold(0, |days: u8, (bit, _): (usize, bool)| days | (1 << bit));
    let skipped: Vec<String> = store
        .event(draft.id.into())
        .map_err(database)?
        .map(|stored: Event| stored.skipped)
        .unwrap_or_default();
    let every: i64 = match draft.every.trim() {
        "" => 1,
        written => written
            .parse()
            .map_err(|_: std::num::ParseIntError| "Write the interval as a number")?,
    };
    let event: Event = Event {
        skipped,
        every,
        id: draft.id.into(),
        title: draft.title.to_string(),
        place: draft.place.to_string(),
        starts,
        ends,
        repeat: usize::try_from(draft.repeat)
            .ok()
            .and_then(|index: usize| Repeat::ALL.get(index).copied())
            .unwrap_or_default(),
        days,
        until: Some(draft.until.to_string()),
        alert: usize::try_from(draft.alert)
            .ok()
            .and_then(|index: usize| ALERTS.get(index).copied())
            .flatten(),
    }
    .checked()?;
    if event.id == 0 {
        store.add_event(&event).map_err(database)?;
    } else {
        store.update_event(&event).map_err(database)?;
    }
    Ok(())
}

/// Deletes an entry. A reminder is cancelled, as the chat does.
fn remove(store: &Store, kind: AgendaKind, id: i64) -> Result<(), String> {
    match kind {
        AgendaKind::Event => store.delete_event(id),
        AgendaKind::Task => store.delete_task(id),
        AgendaKind::Reminder => store.set_reminder_state(id, koi::store::ReminderState::Cancelled),
        AgendaKind::Routine => Ok(()),
    }
    .map_err(|error: rusqlite::Error| error.to_string())
}

/// Leaves out the occurrence of a repeating event that starts on that date.
fn skip(store: &Store, id: i64, date: &str) -> Result<(), String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let mut event: Event = store
        .event(id)
        .map_err(database)?
        .ok_or("It no longer exists")?;
    event.skip(Day::parse(date).ok_or("It no longer exists")?)?;
    store.update_event(&event).map_err(database)
}

/// What the callbacks of the calendar share.
#[derive(Clone)]
struct Page {
    window: Weak<AppWindow>,
    store: Arc<Store>,
    shown: Rc<Cell<Shown>>,
}

impl Page {
    /// Runs an action on the window and shows the calendar again.
    fn apply(&self, action: impl FnOnce(&AppWindow, &Store, &mut Shown)) {
        if let Some(window) = self.window.upgrade() {
            let mut shown: Shown = self.shown.get();
            action(&window, &self.store, &mut shown);
            self.shown.set(shown);
            show(&window, &self.store, shown);
        }
    }
}

/// Reacts to the controls that move around the calendar.
fn connect_navigation(calendar: &Calendar<'_>, page: &Page) {
    let shared: Page = page.clone();
    calendar.on_refresh(move || shared.apply(|_, _, _| {}));

    let shared: Page = page.clone();
    calendar.on_shift_month(move |months: i32| {
        shared.apply(|_, store: &Store, shown: &mut Shown| {
            let current: Day = shown.month.or(shown.selected).unwrap_or(today(store));
            let (year, month, _): (i64, i64, i64) = current.date();
            let moved: i64 = year * 12 + month - 1 + i64::from(months);
            shown.month = Some(Day::from_date(
                moved.div_euclid(12),
                moved.rem_euclid(12) + 1,
                1,
            ));
        });
    });

    let shared: Page = page.clone();
    calendar.on_go_to_today(move || {
        shared.apply(|_, _, shown: &mut Shown| *shown = Shown::default());
    });

    let shared: Page = page.clone();
    calendar.on_select(move |date: SharedString| {
        shared.apply(|window: &AppWindow, _, shown: &mut Shown| {
            show_error(window, "");
            shown.selected = Day::parse(&date);
            shown.month = shown.selected;
        });
    });
}

/// Reacts to the controls that change what the calendar holds.
fn connect_changes(calendar: &Calendar<'_>, page: &Page) {
    let shared: Page = page.clone();
    calendar.on_add(move || {
        shared.apply(|window: &AppWindow, store: &Store, shown: &mut Shown| {
            show_error(window, "");
            let calendar: Calendar<'_> = window.global::<Calendar>();
            calendar.set_draft(new_draft(shown.selected.unwrap_or(today(store))));
            calendar.set_editing(true);
        });
    });

    let shared: Page = page.clone();
    calendar.on_edit(move |kind: AgendaKind, id: i32| {
        shared.apply(|window: &AppWindow, store: &Store, _| {
            let calendar: Calendar<'_> = window.global::<Calendar>();
            match stored_draft(store, kind, id.into()) {
                Ok(draft) => {
                    show_error(window, "");
                    calendar.set_draft(draft);
                    calendar.set_editing(true);
                }
                Err(message) => show_error(window, &message),
            }
        });
    });

    let shared: Page = page.clone();
    calendar.on_save(move |draft: CalendarDraft| {
        shared.apply(|window: &AppWindow, store: &Store, shown: &mut Shown| {
            match save(store, &draft) {
                Ok(day) => {
                    show_error(window, "");
                    window.global::<Calendar>().set_editing(false);
                    shown.selected = day.or(shown.selected);
                    shown.month = shown.selected;
                }
                Err(message) => show_error(window, &message),
            }
        });
    });

    let shared: Page = page.clone();
    calendar.on_set_done(move |id: i32, done: bool| {
        shared.apply(|window: &AppWindow, store: &Store, _| {
            let changed: Result<(), String> = store
                .set_task_done(id.into(), done)
                .map_err(|error: rusqlite::Error| error.to_string());
            show_error(window, changed.err().as_deref().unwrap_or_default());
        });
    });

    let shared: Page = page.clone();
    calendar.on_skip(move |id: i32, date: SharedString| {
        shared.apply(|window: &AppWindow, store: &Store, _| {
            let skipped: Result<(), String> = skip(store, id.into(), &date);
            show_error(window, skipped.err().as_deref().unwrap_or_default());
        });
    });

    let shared: Page = page.clone();
    calendar.on_remove(move |kind: AgendaKind, id: i32| {
        shared.apply(|window: &AppWindow, store: &Store, _| {
            let removed: Result<(), String> = remove(store, kind, id.into());
            show_error(window, removed.err().as_deref().unwrap_or_default());
        });
    });
}

/// Reacts to the controls of the calendar page.
pub fn connect(window: &AppWindow, store: Arc<Store>) {
    let page: Page = Page {
        window: window.as_weak(),
        store,
        shown: Rc::default(),
    };
    let calendar: Calendar<'_> = window.global::<Calendar>();
    connect_navigation(&calendar, &page);
    connect_changes(&calendar, &page);
}
