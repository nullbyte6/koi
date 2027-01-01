//! Routines: their page in the sidebar and the clock that, when they are due, notifies them or
//! has Koi carry them out.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::MutexGuard;
use std::time::{Duration, Instant};

use koi::disk;
use koi::routine::{self, Routine};
use koi::style::Mode;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel, Weak};

use crate::{
    AppWindow, Chats, Conversing, LiveState, RoutineItem, Routines, Session, Setup, Update,
    UpdateStage, VoiceMode, lock, notify,
};

/// Pause between checks for due routines.
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

/// Extensions of the files that a browser is still downloading.
const PARTIAL_EXTENSIONS: [&str; 4] = ["crdownload", "part", "partial", "tmp"];

/// Time a chat must have been quiet before a routine takes the window.
const QUIET_TIME: Duration = Duration::from_secs(60);

/// The disk of Windows is low on space below this part of it, in percent.
const LOW_SPACE_PERCENT: u64 = 10;

/// What was seen at the last check, to tell what has happened since.
#[derive(Default)]
struct Watched {
    started: bool,
    downloads: Option<HashSet<OsString>>,
    low_disk: bool,
}

/// A routine that waits for the window to be free to be carried out.
struct Waiting {
    id: i64,
    request: String,
    external: bool,
}

/// What the page and the clock need.
struct Scheduler {
    conversing: Conversing,
    watched: RefCell<Watched>,
    waiting: RefCell<VecDeque<Waiting>>,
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
    fn create(&self, window: &AppWindow, prompt: &str, time: &str, chosen: &[bool], runs: bool) {
        let days: u8 = chosen
            .iter()
            .enumerate()
            .filter(|(_, chosen): &(usize, &bool)| **chosen)
            .fold(0, |days: u8, (bit, _): (usize, &bool)| days | (1 << bit));
        if prompt.trim().is_empty() || days == 0 {
            show_error(window, "Write what to remind and choose at least one day");
            return;
        }
        let added: Result<i64, String> = routine::parse_trigger(time).and_then(|time: String| {
            self.conversing
                .store
                .add_routine(prompt.trim(), &time, days, runs)
                .map_err(|error: rusqlite::Error| error.to_string())
        });
        self.finish_change(window, added.map(drop));
    }

    /// Reports the outcome of a change and shows the list again.
    fn finish_change(&self, window: &AppWindow, result: Result<(), String>) {
        show_error(window, result.err().as_deref().unwrap_or_default());
        self.list(window);
    }

    /// Fires the routine that is due and moves it to its next occurrence.
    fn check(&self, window: &AppWindow) {
        match self.conversing.store.due_routine() {
            Ok(Some(routine)) => {
                if let Err(error) = self.conversing.store.schedule_next_run(routine.id) {
                    window.set_error_text(format!("Could not schedule: {error}").into());
                    return;
                }
                self.fire(window, &routine);
                self.list(window);
            }
            Ok(None) => {}
            Err(error) => {
                window.set_error_text(format!("Could not read the routines: {error}").into());
            }
        }
    }

    /// Fires the routines of the events that have happened since the last check.
    fn check_events(&self, window: &AppWindow) {
        let routines: Vec<Routine> = match self.conversing.store.routines() {
            Ok(routines) => routines
                .into_iter()
                .filter(|routine: &Routine| {
                    routine.enabled && routine::EVENTS.contains(&routine.time.as_str())
                })
                .collect(),
            Err(error) => {
                window.set_error_text(format!("Could not read the routines: {error}").into());
                return;
            }
        };
        let mut watched: std::cell::RefMut<'_, Watched> = self.watched.borrow_mut();
        let starting: bool = !std::mem::replace(&mut watched.started, true);
        let arrived: Vec<String> = new_downloads(&mut watched.downloads);
        let low_disk: bool = is_disk_low();
        let ran_low: bool = !std::mem::replace(&mut watched.low_disk, low_disk) && low_disk;
        for routine in &routines {
            match routine.time.as_str() {
                routine::ON_START if starting => self.fire(window, routine),
                routine::ON_LOW_DISK if ran_low => self.fire(window, routine),
                routine::ON_DOWNLOAD if !arrived.is_empty() => {
                    let text: String = format!("{}\n{}", routine.prompt, arrived.join(", "));
                    if routine.runs {
                        self.queue(routine.id, text, true);
                    } else {
                        notify_routine(window, "Routine", &text);
                    }
                }
                _ => {}
            }
        }
    }

    /// Notifies a routine, or puts it in line to be carried out.
    fn fire(&self, window: &AppWindow, routine: &Routine) {
        if routine.runs {
            self.queue(routine.id, routine.prompt.clone(), false);
        } else {
            notify_routine(window, "Routine", &routine.prompt);
        }
    }

    /// Puts a routine in line, once. `external` tells that its request holds text that the
    /// user did not write.
    fn queue(&self, id: i64, request: String, external: bool) {
        let mut waiting: std::cell::RefMut<'_, VecDeque<Waiting>> = self.waiting.borrow_mut();
        waiting.retain(|queued: &Waiting| queued.id != id);
        waiting.push_back(Waiting {
            id,
            request,
            external,
        });
    }

    /// Carries out the routine that has waited the longest, once the window is free and the
    /// user is not in the middle of a chat. One deleted or turned off meanwhile is dropped.
    fn run_waiting(&self, window: &AppWindow) {
        if !is_free(window) || !self.is_quiet(window) {
            return;
        }
        let Some(next) = self.waiting.borrow_mut().pop_front() else {
            return;
        };
        let wanted: bool = matches!(
            self.conversing.store.routine(next.id),
            Ok(Some(Routine {
                enabled: true,
                runs: true,
                ..
            }))
        );
        if wanted {
            self.run(window, &next.request, next.external);
        }
    }

    /// Whether nothing is half written and the last reply ended a while ago. An incognito
    /// chat is not interrupted.
    fn is_quiet(&self, window: &AppWindow) -> bool {
        let session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        window.get_prompt().trim().is_empty()
            && !window.get_incognito()
            && session.attachments.is_empty()
            && session
                .last_turn
                .is_none_or(|ended: Instant| ended.elapsed() >= QUIET_TIME)
    }

    /// Sends the request of a routine in a new chat, in agent mode and with the usual
    /// permissions, keeping what was being written.
    fn run(&self, window: &AppWindow, request: &str, external: bool) {
        window.global::<Chats>().invoke_start();
        self.conversing.agent.set_tainted(external);
        let previous: Mode = {
            let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
            session.routine = Some(request.to_string());
            std::mem::replace(&mut session.mode, Mode::Agent)
        };
        let draft: slint::SharedString = window.get_prompt();
        window.set_prompt(request.into());
        window.invoke_send();
        window.set_prompt(draft);
        let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        session.mode = previous;
        if window.get_busy() {
            notify_routine(window, "Routine started", request);
        } else {
            session.routine = None;
        }
    }

    /// Notifies or carries out a routine because the user asked for it on its card.
    fn try_now(&self, window: &AppWindow, id: i64) {
        match self.conversing.store.routine(id) {
            Ok(Some(routine)) if !routine.runs => {
                show_error(window, "");
                notify_routine(window, "Routine", &routine.prompt);
            }
            Ok(Some(routine)) if is_free(window) => {
                show_error(window, "");
                self.run(window, &routine.prompt, false);
            }
            Ok(Some(_)) => show_error(window, "Wait for Koi to finish"),
            Ok(None) => self.list(window),
            Err(error) => show_error(window, &error.to_string()),
        }
    }
}

/// Whether nothing is going on in the window.
fn is_free(window: &AppWindow) -> bool {
    !window.get_busy()
        && window.get_voice_mode() == VoiceMode::Idle
        && window.get_live() == LiveState::Off
        && !window.global::<Setup>().get_active()
        && window.global::<Update>().get_stage() == UpdateStage::Idle
}

/// Shows a notification of a routine, reporting in the window if it could not.
fn notify_routine(window: &AppWindow, title: &str, text: &str) {
    if let Err(message) = notify::show(title, text) {
        window.set_error_text(message.into());
    }
}

/// Names of the finished files of the downloads folder that were not there at the last
/// check. The first check only takes note of what there is.
fn new_downloads(seen: &mut Option<HashSet<OsString>>) -> Vec<String> {
    let Some(entries) = dirs::download_dir().and_then(|folder: PathBuf| fs::read_dir(folder).ok())
    else {
        return Vec::new();
    };
    let present: HashSet<OsString> = entries
        .flatten()
        .filter(|entry: &fs::DirEntry| is_finished(&entry.path()))
        .map(|entry: fs::DirEntry| entry.file_name())
        .collect();
    let arrived: Vec<String> = seen
        .as_ref()
        .map_or_else(Vec::new, |seen: &HashSet<OsString>| {
            present
                .difference(seen)
                .map(|name: &OsString| name.to_string_lossy().into_owned())
                .collect()
        });
    *seen = Some(present);
    arrived
}

/// Whether the path is a file that is not empty nor still being downloaded.
fn is_finished(path: &Path) -> bool {
    let partial: bool = path.extension().is_some_and(|extension: &std::ffi::OsStr| {
        PARTIAL_EXTENSIONS
            .iter()
            .any(|known: &&str| extension.eq_ignore_ascii_case(known))
    });
    !partial
        && fs::metadata(path)
            .is_ok_and(|metadata: fs::Metadata| metadata.is_file() && metadata.len() > 0)
}

/// Whether little space is left on the disk that holds the folder of the user.
fn is_disk_low() -> bool {
    dirs::home_dir()
        .and_then(|home: PathBuf| disk::space(&home).ok())
        .is_some_and(|(free, total): (u64, u64)| free < total / 100 * LOW_SPACE_PERCENT)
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
        runs: routine.runs,
    }
}

/// Reacts to the controls of the routines page and fires the due ones while the returned
/// timer lives.
pub fn connect(window: &AppWindow, conversing: Conversing) -> Timer {
    let scheduler: Rc<Scheduler> = Rc::new(Scheduler {
        conversing,
        watched: RefCell::default(),
        waiting: RefCell::default(),
    });
    connect_page(window, &scheduler);

    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_INTERVAL, move || {
        if let Some(window) = handle.upgrade() {
            scheduler.check(&window);
            scheduler.check_events(&window);
            scheduler.run_waiting(&window);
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
        move |prompt: slint::SharedString,
              time: slint::SharedString,
              days: ModelRc<bool>,
              runs: bool| {
            if let Some(window) = handle.upgrade() {
                let chosen: Vec<bool> = days.iter().collect();
                shared.create(&window, &prompt, &time, &chosen, runs);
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
    routines.on_set_runs(move |id: i32, runs: bool| {
        if let Some(window) = handle.upgrade() {
            let changed: Result<(), String> = shared
                .conversing
                .store
                .set_routine_runs(i64::from(id), runs)
                .map_err(|error: rusqlite::Error| error.to_string());
            shared.finish_change(&window, changed);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Scheduler> = scheduler.clone();
    routines.on_try_now(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            shared.try_now(&window, i64::from(id));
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
