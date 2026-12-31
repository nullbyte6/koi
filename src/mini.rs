//! The mini window, which shows the same chat as the main window over the other
//! applications while the koi swims over the whole screen, and the global shortcuts.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::{Duration, Instant};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use koi::settings::Settings;
use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};
use slint::winit_030::winit::event::WindowEvent as WinitEvent;
use slint::winit_030::winit::monitor::MonitorHandle;
use slint::winit_030::winit::platform::windows::WindowExtWindows;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, SharedString, Timer, TimerMode, Weak};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
    WS_EX_LAYERED,
};

use crate::fish;
use crate::key_hook::{self, Combination};
use crate::{
    AppWindow, Charts, ChatEntry, EntryKind, Form, Forms, KoiWindow, Markdown, MiniWindow,
    Preferences, Theme, VoiceMode, appearance, reply_format, screen_edges, tray,
};

/// Space left between the mini window and the right edge of the screen, in pixels.
const SIDE_GAP: u32 = 24;

/// Space left below the mini window, which clears the taskbar, in pixels.
const BOTTOM_GAP: u32 = 72;

/// Time that the mini window and the koi over the screen take to fade away.
const FADE: Duration = Duration::from_millis(350);

/// A fade that is closing the mini window.
#[derive(Clone, Copy)]
struct Leaving {
    since: Instant,
    to_app: bool,
}

/// The mini window and what it takes to keep it up to date.
struct Mini {
    main: Weak<AppWindow>,
    window: MiniWindow,
    screen: KoiWindow,
    frames: Timer,
    height: Cell<u32>,
    bottom: Cell<i32>,
    placed: Cell<bool>,
    hidden_for_capture: Cell<bool>,
    main_was_minimized: Cell<bool>,
    main_was_focused: Cell<bool>,
    leaving: Cell<Option<Leaving>>,
}

impl Mini {
    /// Shows the mini window, or hides it if it is showing.
    fn toggle(self: &Rc<Self>) {
        if self.window.window().is_visible() && self.leaving.get().is_none() {
            self.leave(false);
        } else {
            self.show();
        }
    }

    /// Puts the mini window on screen with the keyboard in its field.
    fn show(self: &Rc<Self>) {
        let Some(main) = self.main.upgrade() else {
            return;
        };
        self.mirror(&main);
        if self.leaving.take().is_some() {
            set_opacity(&main, 1.0);
        }
        self.set_presence(1.0);
        self.main_was_focused.set(true);
        if let Err(error) = self.screen.show().and_then(|(): ()| self.window.show()) {
            main.set_error_text(format!("Could not open the mini window: {error}").into());
            return;
        }
        let shared: Rc<Self> = self.clone();
        self.frames
            .start(TimerMode::Repeated, fish::FRAME, move || shared.refresh());
        self.focus();
    }

    /// Starts to fade the mini window and the koi over the screen away, bringing in the
    /// main window at the same time when the user returns to it.
    fn leave(&self, to_app: bool) {
        let Some(main) = self.main.upgrade() else {
            return;
        };
        if !self.window.window().is_visible() || self.leaving.get().is_some() {
            return;
        }
        if to_app {
            set_opacity(&main, 0.0);
            tray::reveal(&main);
        }
        self.leaving.set(Some(Leaving {
            since: Instant::now(),
            to_app,
        }));
    }

    /// Moves a fade one frame on and takes everything off the screen when it ends.
    fn fade(&self, main: &AppWindow, leaving: Leaving) {
        let progress: f32 = (leaving.since.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        let eased: f32 = progress * progress * (3.0 - 2.0 * progress);
        self.set_presence(1.0 - eased);
        if leaving.to_app {
            set_opacity(main, eased);
        }
        if progress >= 1.0 {
            self.hide();
        }
    }

    /// Sets how visible the mini window and the koi over the screen are.
    fn set_presence(&self, presence: f32) {
        self.window.set_presence(presence);
        self.screen.set_presence(presence);
    }

    /// Takes the mini window and the koi over the screen off it at once.
    fn hide(&self) {
        self.frames.stop();
        if self
            .leaving
            .take()
            .is_some_and(|leaving: Leaving| leaving.to_app)
            && let Some(main) = self.main.upgrade()
        {
            set_opacity(&main, 1.0);
        }
        self.screen.set_covering(false);
        if let Err(error) = self.window.hide().and_then(|(): ()| self.screen.hide())
            && let Some(main) = self.main.upgrade()
        {
            main.set_error_text(format!("Could not close the mini window: {error}").into());
        }
    }

    /// Gives the mini window the focus of Windows and of its field.
    fn focus(&self) {
        self.window
            .window()
            .with_winit_window(|native: &WinitWindow| {
                native.set_skip_taskbar(true);
                native.focus_window();
            });
        self.window.invoke_focus_input();
    }

    /// Brings the mini window up to date: its content, its place and the fade that closes
    /// it, which also starts when the main window gets the focus.
    fn refresh(&self) {
        let Some(main) = self.main.upgrade() else {
            return;
        };
        self.mirror(&main);
        if let Some(leaving) = self.leaving.get() {
            self.fade(&main, leaving);
            return;
        }
        self.cover_screen();
        self.place();
        let focused: bool = main
            .window()
            .with_winit_window(|native: &WinitWindow| native.has_focus())
            .unwrap_or(false);
        if focused && !self.main_was_focused.replace(focused) {
            self.leave(true);
        }
        self.main_was_focused.set(focused);
    }

    /// Stretches the window of the koi over the screen of the mini window, lets the mouse
    /// through it and gives the focus back to the mini window.
    fn cover_screen(&self) {
        if self.screen.get_covering() {
            return;
        }
        let monitor: Option<MonitorHandle> = self
            .window
            .window()
            .with_winit_window(|native: &WinitWindow| native.current_monitor())
            .flatten();
        let Some(monitor) = monitor else {
            return;
        };
        let covered: Option<bool> = self
            .screen
            .window()
            .with_winit_window(|native: &WinitWindow| cover(native, &monitor));
        if covered == Some(true) {
            self.screen.set_covering(true);
            self.focus();
        }
    }

    /// Copies what the main window shows.
    fn mirror(&self, main: &AppWindow) {
        let reply: ChatEntry = latest_reply(main);
        self.window
            .set_reply_formatted(reply.kind == EntryKind::Assistant);
        self.window.set_reply(reply.content);
        self.window.set_error_text(main.get_error_text());
        self.window.set_confirmation(main.get_confirmation());
        self.window.set_can_isolate(main.get_can_isolate());
        self.window.set_shares_folder(main.get_shares_folder());
        self.window
            .set_confirmation_action(main.get_confirmation_action());
        self.window
            .set_question_options(main.get_question_options());
        self.window.set_busy(main.get_busy());
        self.window.set_voice_mode(main.get_voice_mode());
        self.window.set_recording_time(main.get_recording_time());
        let theme: Theme<'_> = main.global::<Theme>();
        copy_theme(&theme, &self.window.global::<Theme>());
        copy_theme(&theme, &self.screen.global::<Theme>());
        self.window
            .set_placeholder(main.global::<Preferences>().get_placeholder());
    }

    /// Starts in the lower right corner and then keeps the lower edge still while the
    /// height changes, wherever the user dragged the window, without leaving the screen.
    fn place(&self) {
        self.window
            .window()
            .with_winit_window(|native: &WinitWindow| {
                let size: PhysicalSize<u32> = native.outer_size();
                if size.height == 0 {
                    return;
                }
                screen_edges::keep(native);
                let previous: u32 = self.height.replace(size.height);
                if !self.placed.get() {
                    self.placed.set(corner(native, size));
                    self.focus_native(native);
                    self.keep_bottom(native, size);
                } else if previous == size.height {
                    self.keep_bottom(native, size);
                } else if let Ok(position) = native.outer_position() {
                    let top: i32 = self.bottom.get() - size.height as i32;
                    native.set_outer_position(PhysicalPosition::new(position.x, top));
                }
            });
    }

    /// Remembers where the lower edge of the window is.
    fn keep_bottom(&self, native: &WinitWindow, size: PhysicalSize<u32>) {
        if let Ok(position) = native.outer_position() {
            self.bottom.set(position.y + size.height as i32);
        }
    }

    /// Takes the focus once the native window exists.
    fn focus_native(&self, native: &WinitWindow) {
        native.set_skip_taskbar(true);
        native.focus_window();
        self.window.invoke_focus_input();
    }

    /// Sends what was typed through the main window, keeping what is half written there.
    fn send(&self) {
        let Some(main) = self.main.upgrade() else {
            return;
        };
        let text: SharedString = self.window.get_prompt();
        let occupied: bool = main.get_busy() && main.get_question_options().row_count() == 0;
        if text.trim().is_empty() || occupied || main.get_voice_mode() != VoiceMode::Idle {
            return;
        }
        let draft: SharedString = main.get_prompt();
        main.set_prompt(text);
        main.invoke_send();
        main.set_prompt(draft);
        self.window.set_prompt(SharedString::new());
    }

    /// Gets both windows out of the way of a picture of the screen, or brings back the
    /// ones that were showing.
    fn step_aside(self: &Rc<Self>, aside: bool) {
        let Some(main) = self.main.upgrade() else {
            return;
        };
        if aside {
            self.main_was_minimized.set(main.window().is_minimized());
            self.hidden_for_capture
                .set(self.window.window().is_visible());
            if self.hidden_for_capture.get() {
                self.hide();
            }
            if !tray::is_hidden(&main) {
                main.window().set_minimized(true);
            }
        } else {
            if !tray::is_hidden(&main) {
                main.window().set_minimized(self.main_was_minimized.get());
            }
            if self.hidden_for_capture.take() {
                self.show();
            }
        }
    }
}

/// Gives one window the colors, fonts and shapes of another.
fn copy_theme(theme: &Theme<'_>, own: &Theme<'_>) {
    own.set_custom_accent(theme.get_custom_accent());
    own.set_chosen_accent(theme.get_chosen_accent());
    own.set_high_contrast(theme.get_high_contrast());
    own.set_appearance(theme.get_appearance());
    own.set_font(theme.get_font());
    own.set_code_font(theme.get_code_font());
    own.set_text_size(theme.get_text_size());
    own.set_code_size(theme.get_code_size());
    own.set_roundness(theme.get_roundness());
    own.set_density(theme.get_density());
}

/// Makes a window fill a screen, out of the taskbar and out of the way of the mouse. It
/// stops one pixel short, so that Windows does not take it for an application in full
/// screen. Tells whether the window already has that size.
fn cover(native: &WinitWindow, monitor: &MonitorHandle) -> bool {
    let screen: PhysicalSize<u32> = monitor.size();
    let wanted: PhysicalSize<u32> = PhysicalSize::new(screen.width, screen.height - 1);
    native.set_skip_taskbar(true);
    native.set_outer_position(monitor.position());
    let _ = native.set_cursor_hittest(false);
    let covers: bool = native.inner_size() == wanted;
    if !covers {
        let _ = native.request_inner_size(wanted);
    }
    covers
}

/// Makes the whole main window see-through by a share, from 0 when it cannot be seen to 1
/// when it is solid again.
fn set_opacity(main: &AppWindow, opacity: f32) {
    main.window().with_winit_window(|native: &WinitWindow| {
        let Ok(handle) = native.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let window: HWND = HWND(win32.hwnd.get() as *mut c_void);
        let layered: isize = WS_EX_LAYERED.0 as isize;
        unsafe {
            let style: isize = GetWindowLongPtrW(window, GWL_EXSTYLE);
            if opacity >= 1.0 {
                SetWindowLongPtrW(window, GWL_EXSTYLE, style & !layered);
                return;
            }
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | layered);
            let alpha: u8 = (opacity.max(0.0) * 255.0) as u8;
            let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
        }
    });
}

/// Moves the window to the lower right corner of its screen, and tells whether it could.
fn corner(native: &WinitWindow, size: PhysicalSize<u32>) -> bool {
    let Some(monitor): Option<MonitorHandle> = native.current_monitor() else {
        return false;
    };
    let screen: PhysicalSize<u32> = monitor.size();
    let origin: PhysicalPosition<i32> = monitor.position();
    native.set_outer_position(PhysicalPosition::new(
        origin.x + screen.width.saturating_sub(size.width + SIDE_GAP) as i32,
        origin.y + screen.height.saturating_sub(size.height + BOTTOM_GAP) as i32,
    ));
    true
}

/// The newest message since the last one of the user, if there is any.
fn latest_reply(main: &AppWindow) -> ChatEntry {
    let entries: ModelRc<ChatEntry> = main.get_entries();
    (0..entries.row_count())
        .rev()
        .filter_map(|row: usize| entries.row_data(row))
        .find(|entry: &ChatEntry| entry.kind != EntryKind::Result)
        .filter(|entry: &ChatEntry| !matches!(entry.kind, EntryKind::User))
        .unwrap_or_default()
}

/// Wires the controls of the mini window to the main one.
fn connect_controls(mini: &Rc<Mini>) {
    let shared: Rc<Mini> = mini.clone();
    mini.window.on_send(move || shared.send());

    let shared: Rc<Mini> = mini.clone();
    mini.window.on_expand(move || shared.leave(true));

    let shared: Rc<Mini> = mini.clone();
    mini.window.on_dismiss(move || shared.leave(false));

    let shared: Rc<Mini> = mini.clone();
    mini.window.on_drag(move || {
        shared
            .window
            .window()
            .with_winit_window(|native: &WinitWindow| native.drag_window());
    });

    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.on_stop(move || {
        if let Some(main) = main.upgrade() {
            main.invoke_stop();
        }
    });

    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.on_choose(move |option: SharedString| {
        if let Some(main) = main.upgrade() {
            main.invoke_choose(option);
        }
    });

    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.on_answer(move |approved: bool| {
        if let Some(main) = main.upgrade() {
            main.invoke_answer(approved);
        }
    });

    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.on_isolate(move || {
        if let Some(main) = main.upgrade() {
            main.invoke_isolate();
        }
    });

    connect_voice(mini);
}

/// Draws the forms of the replies again and sends what their buttons say through the main
/// window.
fn connect_forms(mini: &Mini) {
    mini.window
        .global::<Forms>()
        .on_change(reply_format::change_form);
    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.global::<Forms>().on_send(move |form: Form| {
        if let Some(main) = main.upgrade()
            && let Some(message) = reply_format::form_message(&form)
        {
            main.invoke_choose(message.into());
        }
    });
}

/// Wires the recording buttons of the mini window.
fn connect_voice(mini: &Rc<Mini>) {
    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.on_finish_recording(move || {
        if let Some(main) = main.upgrade() {
            main.invoke_finish_recording();
        }
    });

    let main: Weak<AppWindow> = mini.main.clone();
    mini.window.on_cancel_recording(move || {
        if let Some(main) = main.upgrade() {
            main.invoke_cancel_recording();
        }
    });
}

/// Fades the main window when the mini one hears first that Windows changed between
/// light and dark, as the change reaches both at once.
fn follow_windows(mini: &Mini) {
    let main: Weak<AppWindow> = mini.main.clone();
    mini.window
        .window()
        .on_winit_window_event(move |_: &slint::Window, event: &WinitEvent| {
            if matches!(event, WinitEvent::ThemeChanged(_))
                && let Some(main) = main.upgrade()
            {
                appearance::follow_windows(&main);
            }
            EventResult::Propagate
        });
}

/// Keys that bring the selected text to the mini window.
const SELECTION_SHORTCUT: &str = "Ctrl+Alt+K";

/// Keys that bring a part of the screen to the mini window.
const SCREEN_SHORTCUT: &str = "Ctrl+Alt+S";

/// The shortcuts for the whole of Windows: the chosen one, which opens the mini window, and
/// the fixed ones that bring the selection or a part of the screen. They work while this
/// lives.
struct Shortcut {
    manager: GlobalHotKeyManager,
    registered: Cell<Option<HotKey>>,
}

impl Shortcut {
    /// Prepares the shortcut of a window, with no keys yet.
    fn new(window: &AppWindow) -> Result<Self, global_hotkey::Error> {
        let manager: GlobalHotKeyManager = GlobalHotKeyManager::new()?;
        let selection: Option<u32> = register_fixed(window, &manager, SELECTION_SHORTCUT);
        let screen: Option<u32> = register_fixed(window, &manager, SCREEN_SHORTCUT);
        let handle: Weak<AppWindow> = window.as_weak();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
                    if Some(event.id) == selection {
                        window.invoke_grab_selection();
                    } else if Some(event.id) == screen {
                        window.invoke_grab_screen();
                    } else {
                        window.invoke_toggle_mini();
                    }
                });
            }
        }));
        Ok(Self {
            manager,
            registered: Cell::new(None),
        })
    }

    /// Takes a combination such as `Ctrl+Shift+K` in place of the previous one, which stays
    /// if the new one cannot be had. Those with the Windows key are taken with the keyboard
    /// hook, so that they override the ones of Windows.
    fn replace(&self, keys: &str) -> Result<(), String> {
        if key_hook::is_reserved(keys) {
            return Err("Windows needs it".to_string());
        }
        if let Some(combination) =
            Combination::parse(keys).filter(|combination: &Combination| combination.windows)
        {
            key_hook::take(Some(combination))?;
            return self.unregister();
        }
        let hotkey: HotKey = keys
            .parse()
            .map_err(|error: global_hotkey::hotkey::HotKeyParseError| error.to_string())?;
        if self.registered.get() != Some(hotkey) {
            self.manager
                .register(hotkey)
                .map_err(|error: global_hotkey::Error| error.to_string())?;
            self.unregister()?;
            self.registered.set(Some(hotkey));
        }
        key_hook::take(None)
    }

    /// Gives back the keys registered before, if any.
    fn unregister(&self) -> Result<(), String> {
        match self.registered.take() {
            Some(previous) => self
                .manager
                .unregister(previous)
                .map_err(|error: global_hotkey::Error| error.to_string()),
            None => Ok(()),
        }
    }
}

/// Registers one of the fixed shortcuts and returns its identifier, reporting in the window
/// if another program has it.
fn register_fixed(window: &AppWindow, manager: &GlobalHotKeyManager, keys: &str) -> Option<u32> {
    let registered: Result<u32, String> = keys
        .parse()
        .map_err(|error: global_hotkey::hotkey::HotKeyParseError| error.to_string())
        .and_then(|hotkey: HotKey| {
            manager
                .register(hotkey)
                .map(|()| hotkey.id())
                .map_err(|error: global_hotkey::Error| error.to_string())
        });
    registered
        .inspect_err(|error: &String| {
            window.set_error_text(format!("Could not use {keys}: {error}").into());
        })
        .ok()
}

/// Toggles the mini window when the keyboard hook hears its shortcut, keeps the one that it
/// records and tells it when to record.
fn connect_key_hook(window: &AppWindow) {
    let handle: Weak<AppWindow> = window.as_weak();
    key_hook::listen(move |event: key_hook::Event| {
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| match event {
            key_hook::Event::Pressed => window.invoke_toggle_mini(),
            key_hook::Event::Recorded(keys) => window.invoke_keep_shortcut(keys.into()),
        });
    });
    let handle: Weak<AppWindow> = window.as_weak();
    window.on_record_keys(move |recording: bool| {
        if let (Err(error), Some(window)) = (key_hook::record(recording), handle.upgrade()) {
            window.set_error_text(format!("Could not read the keyboard: {error}").into());
        }
    });
}

/// Registers the stored shortcut and replaces it when the settings ask for another.
fn connect_shortcut(window: &AppWindow, keys: &str) {
    let shortcut: Result<Shortcut, String> =
        Shortcut::new(window).map_err(|error: global_hotkey::Error| error.to_string());
    let handle: Weak<AppWindow> = window.as_weak();
    window.on_apply_shortcut(move |keys: SharedString| {
        let applied: Result<(), String> = shortcut
            .as_ref()
            .map_err(String::clone)
            .and_then(|shortcut: &Shortcut| shortcut.replace(&keys));
        if let (Err(error), Some(window)) = (&applied, handle.upgrade()) {
            window.set_error_text(format!("Could not use {keys}: {error}").into());
        }
        applied.is_ok()
    });
    window.invoke_apply_shortcut(keys.into());
}

/// Creates the mini window and its shortcut, and returns the window where the koi swims
/// while it is open.
pub fn connect(
    window: &AppWindow,
    settings: Rc<RefCell<Settings>>,
) -> Result<Weak<KoiWindow>, PlatformError> {
    let keys: String = settings.borrow().mini_shortcut.clone();
    let mini: Rc<Mini> = Rc::new(Mini {
        main: window.as_weak(),
        window: MiniWindow::new()?,
        screen: KoiWindow::new()?,
        frames: Timer::default(),
        height: Cell::new(0),
        bottom: Cell::new(0),
        placed: Cell::new(false),
        hidden_for_capture: Cell::new(false),
        main_was_minimized: Cell::new(false),
        main_was_focused: Cell::new(false),
        leaving: Cell::new(None),
    });
    mini.window
        .global::<Markdown>()
        .on_parse(reply_format::parse);
    mini.window.global::<Charts>().on_draw(reply_format::redraw);
    connect_forms(&mini);
    follow_windows(&mini);
    connect_controls(&mini);

    let shared: Rc<Mini> = mini.clone();
    window.on_toggle_mini(move || shared.toggle());

    let shared: Rc<Mini> = mini.clone();
    window.on_show_mini(move || shared.show());

    let screen: Weak<KoiWindow> = mini.screen.as_weak();
    window.on_step_aside(move |aside: bool| mini.step_aside(aside));

    connect_key_hook(window);
    connect_shortcut(window, &keys);
    Ok(screen)
}
