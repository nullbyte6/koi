//! Routines: their page in the sidebar and the clock that runs them when they are due.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::MutexGuard;
use std::time::{Duration, Instant};

use koi::routine::{self, Routine};
use koi::style::Mode;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel, Weak};

use crate::{
    AppWindow, Conversing, EntryKind, RoutineItem, Routines, Session, VoiceMode, chats, lock,
    notify, push_entry,
};

/// Pause between checks for due routines.
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

/// Time a chat must have been quiet before a routine takes the window.
const QUIET_TIME: Duration = Duration::from_secs(60);

/// What the page and the clock need.
struct Scheduler {
    conversing: Conversing,
    workspace: PathBuf,
}

impl Scheduler {
    /// Shows the stored routines.
    fn list(&self, window: &AppWindow) {
        match self.conversing.store.routines() {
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
            show_error(window, "Write what to do and choose at least one day");
            return;
        }
        let added: Result<i64, String> = routine::parse_time(time).and_then(|time: String| {
            self.conversing
                .store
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

    /// Runs the routine that is due, once the window is free for it.
    fn check(&self, window: &AppWindow) {
        if !self.is_free(window) || !self.is_quiet(window) {
            return;
        }
        let due: rusqlite::Result<Option<Routine>> = self.conversing.store.due_routine();
        match due {
            Ok(Some(routine)) => {
                if let Err(error) = self.conversing.store.schedule_next_run(routine.id) {
                    window.set_error_text(format!("Could not schedule: {error}").into());
                    return;
                }
                self.run(window, &routine);
                self.list(window);
            }
            Ok(None) => {}
            Err(error) => {
                window.set_error_text(format!("Could not read the routines: {error}").into());
            }
        }
    }

    /// Whether nothing is going on in the window.
    fn is_free(&self, window: &AppWindow) -> bool {
        !window.get_busy()
            && window.get_voice_mode() == VoiceMode::Idle
            && window.get_playing_note() < 0
    }

    /// Whether the user is not in the middle of a chat: nothing is half written and the
    /// last reply ended a while ago.
    fn is_quiet(&self, window: &AppWindow) -> bool {
        let session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        window.get_prompt().trim().is_empty()
            && session.attachments.is_empty()
            && session
                .last_turn
                .is_none_or(|ended: Instant| ended.elapsed() >= QUIET_TIME)
    }

    /// Carries out a routine in a new chat, in agent mode and with the usual permissions.
    fn run(&self, window: &AppWindow, routine: &Routine) {
        chats::clear(window, &self.conversing, &self.workspace);
        push_entry(window, EntryKind::User, routine.prompt.as_str().into());
        let turn: u64 = self.conversing.open_turn(window);
        let previous: Mode = {
            let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
            session.routine = Some(routine.prompt.clone());
            std::mem::replace(&mut session.mode, Mode::Agent)
        };
        let request: String = format!(
            "This is a routine the user scheduled earlier. Carry it out now:\n{}",
            routine.prompt
        );
        self.conversing.reply_to(window, &request, turn);
        lock(&self.conversing.session).mode = previous;
        if let Err(message) = notify::show("Routine started", &routine.prompt) {
            window.set_error_text(message.into());
        }
    }

    /// Runs a routine because the user asked for it on its card.
    fn run_now(&self, window: &AppWindow, id: i64) {
        if !self.is_free(window) {
            show_error(window, "Wait for Koi to finish");
            return;
        }
        match self.conversing.store.routine(id) {
            Ok(Some(routine)) => {
                show_error(window, "");
                self.run(window, &routine);
            }
            Ok(None) => self.list(window),
            Err(error) => show_error(window, &error.to_string()),
        }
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

/// Reacts to the controls of the routines page and runs the due ones while the returned
/// timer lives.
pub fn connect(window: &AppWindow, conversing: Conversing, workspace: PathBuf) -> Timer {
    let scheduler: Rc<Scheduler> = Rc::new(Scheduler {
        conversing,
        workspace,
    });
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
                .conversing
                .store
                .set_routine_enabled(i64::from(id), enabled)
                .map_err(|error: rusqlite::Error| error.to_string());
            shared.finish_change(&window, changed);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_run_now(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            shared.run_now(&window, i64::from(id));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_remove(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            let removed: Result<(), String> = shared
                .conversing
                .store
                .delete_routine(i64::from(id))
                .map_err(|error: rusqlite::Error| error.to_string());
            shared.finish_change(&window, removed);
        }
    });
}
