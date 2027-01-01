//! Delivers the reminders, tasks and event alerts that become due and carries out what the user answers
//! on their notifications.

use std::sync::Arc;
use std::time::Duration;

use koi::calendar::Event;
use koi::store::{Reminder, Store, Task};
use slint::{ComponentHandle, Weak};
use tokio::runtime::Handle;

use crate::notify::{self, Labels, Response};
use crate::{AppWindow, Calendar, EntryKind, NotificationLabels, push_entry};

/// Pause between checks for due reminders and tasks.
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

/// What a notification is about.
#[derive(Clone, Copy)]
enum Subject {
    Reminder(i64),
    Task(i64),
    Event(i64),
}

/// A reminder, a task or an event whose time has come.
struct Alert {
    subject: Subject,
    content: String,
    due_at: String,
}

/// Takes everything that is due, so that it is delivered only once.
fn take_due(store: &Store) -> rusqlite::Result<Vec<Alert>> {
    let reminders: Vec<Reminder> = store.take_due_reminders()?;
    let mut alerts: Vec<Alert> = reminders
        .into_iter()
        .map(|reminder: Reminder| Alert {
            subject: Subject::Reminder(reminder.id),
            content: reminder.content,
            due_at: reminder.due_at,
        })
        .collect();
    let tasks: Vec<Task> = store.take_due_tasks()?;
    alerts.extend(tasks.into_iter().map(|task: Task| Alert {
        subject: Subject::Task(task.id),
        content: task.content,
        due_at: task.due_at.unwrap_or_default(),
    }));
    let events: Vec<Event> = store.take_due_events()?;
    let now: String = store.time_after(0)?;
    alerts.extend(events.into_iter().map(|event: Event| {
        let start: String = event.announced_start(&now);
        Alert {
            subject: Subject::Event(event.id),
            due_at: if event.place.is_empty() {
                start
            } else {
                format!("{start} · {}", event.place)
            },
            content: event.title,
        }
    }));
    Ok(alerts)
}

/// Shows each reminder, task and event in the conversation and notifies it when it becomes due.
///
/// Those that expired while the application was closed appear at startup.
pub fn watch(window: &AppWindow, store: Arc<Store>, runtime: &Handle) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        loop {
            match take_due(&store) {
                Ok(alerts) => {
                    for alert in alerts {
                        let store: Arc<Store> = store.clone();
                        let _ = window_handle.upgrade_in_event_loop(move |window: AppWindow| {
                            deliver(&window, store, alert);
                        });
                    }
                }
                Err(error) => {
                    let text: String = format!("Could not read what is due: {error}");
                    let _ = window_handle.upgrade_in_event_loop(move |window: AppWindow| {
                        window.set_error_text(text.into());
                    });
                }
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

/// Adds one alert to the conversation and shows its notification.
fn deliver(window: &AppWindow, store: Arc<Store>, alert: Alert) {
    let text: String = format!("{}\n{}", alert.content, alert.due_at);
    push_entry(window, EntryKind::Reminder, text.into());

    let labels: NotificationLabels = window.get_notification_labels();
    let title: &str = match alert.subject {
        Subject::Reminder(_) => &labels.reminder,
        Subject::Task(_) => &labels.task,
        Subject::Event(_) => &labels.event,
    };
    let buttons: Labels<'_> = Labels {
        accept: &labels.accept,
        snooze: &labels.snooze,
        delay: &labels.delay,
        done: &labels.done,
        hour: &labels.hour,
        six_hours: &labels.six_hours,
        day: &labels.day,
    };
    let window_handle: Weak<AppWindow> = window.as_weak();
    let subject: Subject = alert.subject;
    let shown: Result<(), String> = notify::show_due(
        title,
        &alert.content,
        &buttons,
        move |response: Response| answer(&store, &window_handle, subject, response),
    );
    if let Err(message) = shown {
        window.set_error_text(message.into());
    }
}

/// Carries out the button pressed on a notification and updates the calendar.
fn answer(store: &Store, window: &Weak<AppWindow>, subject: Subject, response: Response) {
    let result: rusqlite::Result<()> = apply(store, subject, response);
    let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
        if let Err(error) = result {
            window.set_error_text(format!("Could not save the answer: {error}").into());
        }
        window.global::<Calendar>().invoke_refresh();
    });
}

/// Saves the answer. A delivered reminder or event that is done needs no change.
fn apply(store: &Store, subject: Subject, response: Response) -> rusqlite::Result<()> {
    match (subject, response) {
        (Subject::Reminder(_) | Subject::Event(_), Response::Done) => Ok(()),
        (Subject::Event(id), Response::Postpone(minutes)) => {
            store.postpone_event(id, &store.time_after(minutes)?)
        }
        (Subject::Reminder(id), Response::Postpone(minutes)) => {
            store.postpone_reminder(id, &store.time_after(minutes)?)
        }
        (Subject::Task(id), Response::Done) => store.set_task_done(id, true),
        (Subject::Task(id), Response::Postpone(minutes)) => {
            store.postpone_task(id, &store.time_after(minutes)?)
        }
    }
}
