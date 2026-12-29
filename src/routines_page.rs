//! Routines: their page in the sidebar and the clock that notifies when they are due.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use koi::routine::{self, Routine};
use koi::store::Store;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel, Weak};

use crate::{AppWindow, RoutineItem, Routines, notify};

/// Pause between checks for due routines.
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

/// What the page and the clock need.
struct Scheduler {
    store: Arc<Store>,
}

impl Scheduler {
    /// Shows the stored routines.
    fn list(&self, window: &AppWindow) {
        match self.store.routines() {
            Ok(routines) => {
                let items: Vec<RoutineItem> = routines.iter().map(item).collect();
                window
                    .global::<Routines>()
                    .set_items(ModelRc::new(VecModel::from(items)));
            }
            Err(error) => show_error(window, &error.to_string()),
        }
    }

    /// Schedules the routine written in the form.
    fn create(&self, window: &AppWindow, prompt: &str, time: &str, chosen: &[bool]) {
        let days: u8 = chosen
            .iter()
            .enumerate()
            .filter(|(_, chosen): &(usize, &bool)| **chosen)
            .fold(0, |days: u8, (bit, _): (usize, &bool)| days | (1 << bit));
        if prompt.trim().is_empty() || days == 0 {
            show_error(window, "Write what to remind and choose at least one day");
            return;
        }
        let added: Result<i64, String> = routine::parse_time(time).and_then(|time: String| {
            self.store
                .add_routine(prompt.trim(), &time, days)
                .map_err(|error: rusqlite::Error| error.to_string())
        });
        self.finish_change(window, added.map(drop));
    }

    /// Reports the outcome of a change and shows the list again.
    fn finish_change(&self, window: &AppWindow, result: Result<(), String>) {
        show_error(window, result.err().as_deref().unwrap_or_default());
        self.list(window);
    }

    /// Notifies the routine that is due and moves it to its next occurrence.
    fn check(&self, window: &AppWindow) {
        match self.store.due_routine() {
            Ok(Some(routine)) => {
                if let Err(error) = self.store.schedule_next_run(routine.id) {
                    window.set_error_text(format!("Could not schedule: {error}").into());
                    return;
                }
                announce(window, &routine);
                self.list(window);
            }
            Ok(None) => {}
            Err(error) => {
                window.set_error_text(format!("Could not read the routines: {error}").into());
            }
        }
    }

    /// Notifies a routine because the user asked for it on its card.
    fn notify_now(&self, window: &AppWindow, id: i64) {
        match self.store.routine(id) {
            Ok(Some(routine)) => {
                show_error(window, "");
                announce(window, &routine);
            }
            Ok(None) => self.list(window),
            Err(error) => show_error(window, &error.to_string()),
        }
    }
}

/// Shows the notification of a routine, reporting in the window if it could not.
fn announce(window: &AppWindow, routine: &Routine) {
    if let Err(message) = notify::show("Routine", &routine.prompt) {
        window.set_error_text(message.into());
    }
}

/// Shows why a change could not be made, or clears it with an empty message.
fn show_error(window: &AppWindow, message: &str) {
    window.global::<Routines>().set_error(message.into());
}

/// A routine as the interface understands it.
fn item(routine: &Routine) -> RoutineItem {
    let days: Vec<bool> = (0..7)
        .map(|bit: u8| routine.days & (1 << bit) != 0)
        .collect();
    RoutineItem {
        id: i32::try_from(routine.id).unwrap_or_default(),
        prompt: routine.prompt.as_str().into(),
        time: routine.time.as_str().into(),
        days: ModelRc::new(VecModel::from(days)),
        enabled: routine.enabled,
    }
}

/// Reacts to the controls of the routines page and notifies the due ones while the returned
/// timer lives.
pub fn connect(window: &AppWindow, store: Arc<Store>) -> Timer {
    let scheduler: Rc<Scheduler> = Rc::new(Scheduler { store });
    connect_page(window, &scheduler);

    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_INTERVAL, move || {
        if let Some(window) = handle.upgrade() {
            scheduler.check(&window);
        }
    });
    timer
}

/// Reacts to the controls of the routines page.
fn connect_page(window: &AppWindow, scheduler: &Rc<Scheduler>) {
    let routines: Routines<'_> = window.global::<Routines>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_refresh(move || {
        if let Some(window) = handle.upgrade() {
            shared.list(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_create(
        move |prompt: slint::SharedString, time: slint::SharedString, days: ModelRc<bool>| {
            if let Some(window) = handle.upgrade() {
                let chosen: Vec<bool> = days.iter().collect();
                shared.create(&window, &prompt, &time, &chosen);
            }
        },
    );

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_set_enabled(move |id: i32, enabled: bool| {
        if let Some(window) = handle.upgrade() {
            let changed: Result<(), String> = shared
                .store
                .set_routine_enabled(i64::from(id), enabled)
                .map_err(|error: rusqlite::Error| error.to_string());
            shared.finish_change(&window, changed);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_notify_now(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            shared.notify_now(&window, i64::from(id));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_remove(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            let removed: Result<(), String> = shared
                .store
                .delete_routine(i64::from(id))
                .map_err(|error: rusqlite::Error| error.to_string());
            shared.finish_change(&window, removed);
        }
    });
}
