//! Ripples over the window: clicks and drags of the mouse disturb a pool of water as
//! large as the window, whose glints are drawn on top of the interface.

use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::time::{Duration, Instant};

use koi::water::{Block, Water};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent as WinitEvent};
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, Weak};

use crate::{AppWindow, Preferences, Theme};

/// Side of one cell of the water, in logical pixels.
const CELL: f32 = 4.0;

/// Pause between two frames of the water.
const FRAME: Duration = Duration::from_millis(33);

/// Steps of the water in each frame.
const STEPS: usize = 2;

/// Radius, in cells, and force of the drop of a click.
const CLICK: (f32, f32) = (5.0, 4.0);

/// Radius, in cells, and force of each drop of a drag.
const DRAG: (f32, f32) = (3.0, 1.6);

/// Radius, in cells, and force of each drop of the wake of the koi.
const WAKE: (f32, f32) = (3.0, 0.35);

/// Least distance between two drops of a drag, in logical pixels.
const DRAG_SPACING: f32 = 12.0;

/// The water, the mouse that disturbs it and the timer that moves it.
#[derive(Default)]
struct Pool {
    water: Water,
    timer: Timer,
    pointer: (f32, f32),
    last_drop: (f32, f32),
    pressed: bool,
    last_input: Option<Instant>,
}

/// Handle to the ripples of the window, which its clones share.
#[derive(Clone, Default)]
pub struct Ripples(Rc<RefCell<Pool>>);

impl Ripples {
    /// Follows the mouse, leaving every event to the interface as well.
    pub fn follow(&self, window: &AppWindow, event: &WinitEvent) {
        if matches!(
            event,
            WinitEvent::CursorMoved { .. }
                | WinitEvent::MouseInput { .. }
                | WinitEvent::MouseWheel { .. }
                | WinitEvent::KeyboardInput { .. }
        ) {
            self.0.borrow_mut().last_input = Some(Instant::now());
        }
        match event {
            WinitEvent::CursorMoved { position, .. } => {
                let scale: f32 = window.window().scale_factor();
                let point: (f32, f32) = (position.x as f32 / scale, position.y as f32 / scale);
                self.move_to(window, point);
            }
            WinitEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.press(window, *state == ElementState::Pressed),
            WinitEvent::CursorLeft { .. } => self.0.borrow_mut().pressed = false,
            _ => {}
        }
    }

    /// Where the mouse was last seen over the window, in logical pixels.
    pub fn pointer(&self) -> Option<(f32, f32)> {
        let pointer: (f32, f32) = self.0.borrow().pointer;
        (pointer != (0.0, 0.0)).then_some(pointer)
    }

    /// When the mouse or the keyboard was last used over the window.
    pub fn last_input(&self) -> Option<Instant> {
        self.0.borrow().last_input
    }

    /// Splashes a point of the window, given in logical pixels.
    pub fn splash(&self, window: &AppWindow, point: (f32, f32)) {
        self.disturb(window, point, CLICK.0, CLICK.1);
    }

    /// Leaves the wake of the koi at a point of the window, given in logical pixels.
    pub fn wake(&self, window: &AppWindow, point: (f32, f32)) {
        self.disturb(window, point, WAKE.0, WAKE.1);
    }

    /// Drops water at a point of the window, given in logical pixels.
    fn disturb(&self, window: &AppWindow, point: (f32, f32), radius: f32, force: f32) {
        if !window.global::<Preferences>().get_ripples() {
            return;
        }
        let mut pool: RefMut<'_, Pool> = self.0.borrow_mut();
        let (columns, rows): (usize, usize) = grid(window);
        pool.water.resize(columns, rows);
        pool.water.set_wall(prompt_box(window));
        pool.water
            .drop_at(point.0 / CELL, point.1 / CELL, radius, force);
        if !pool.timer.running() {
            let ripples: Self = self.clone();
            let handle: Weak<AppWindow> = window.as_weak();
            pool.timer.start(TimerMode::Repeated, FRAME, move || {
                if let Some(window) = handle.upgrade() {
                    ripples.advance(&window);
                }
            });
        }
    }

    /// Remembers where the mouse is and leaves a trail while its button is held.
    fn move_to(&self, window: &AppWindow, point: (f32, f32)) {
        let trailing: bool = {
            let mut pool: RefMut<'_, Pool> = self.0.borrow_mut();
            pool.pointer = point;
            let travelled: f32 = (point.0 - pool.last_drop.0).hypot(point.1 - pool.last_drop.1);
            let far: bool = pool.pressed && travelled >= DRAG_SPACING;
            if far {
                pool.last_drop = point;
            }
            far
        };
        if trailing {
            self.disturb(window, point, DRAG.0, DRAG.1);
        }
    }

    /// Drops water where the button goes down.
    fn press(&self, window: &AppWindow, pressed: bool) {
        let point: (f32, f32) = {
            let mut pool: RefMut<'_, Pool> = self.0.borrow_mut();
            pool.pressed = pressed;
            pool.last_drop = pool.pointer;
            pool.pointer
        };
        if pressed {
            self.disturb(window, point, CLICK.0, CLICK.1);
        }
    }

    /// Moves the water one frame on and draws it, stopping once it is still, switched
    /// off or out of sight.
    fn advance(&self, window: &AppWindow) {
        let mut pool: RefMut<'_, Pool> = self.0.borrow_mut();
        let minimized: bool = window
            .window()
            .with_winit_window(|native: &WinitWindow| native.is_minimized() == Some(true))
            .unwrap_or(false);
        let mut moving: bool = window.global::<Preferences>().get_ripples() && !minimized;
        if moving {
            let (columns, rows): (usize, usize) = grid(window);
            pool.water.resize(columns, rows);
            pool.water.set_wall(prompt_box(window));
            for _ in 0..STEPS {
                moving = pool.water.step();
            }
        }
        if moving {
            window.set_ripple_picture(picture(window, &pool.water));
        } else {
            pool.water.calm();
            pool.timer.stop();
            window.set_ripple_picture(Image::default());
        }
    }
}

/// Columns and rows of cells that cover the window.
fn grid(window: &AppWindow) -> (usize, usize) {
    let size: slint::LogicalSize = window
        .window()
        .size()
        .to_logical(window.window().scale_factor());
    (
        (size.width / CELL).ceil() as usize,
        (size.height / CELL).ceil() as usize,
    )
}

/// Cells taken by the prompt box, against which the waves bounce. They reach half a
/// cell past it, so the stretched picture leaves no glint inside.
fn prompt_box(window: &AppWindow) -> Block {
    let start = |edge: f32| -> usize { (edge / CELL - 0.5).floor().max(0.0) as usize };
    let end = |edge: f32| -> usize { (edge / CELL + 0.5).ceil().max(0.0) as usize };
    let (x, y): (f32, f32) = (window.get_prompt_box_x(), window.get_prompt_box_y());
    let left: usize = start(x);
    let top: usize = start(y);
    Block {
        left,
        top,
        width: end(x + window.get_prompt_box_width()).saturating_sub(left),
        height: end(y + window.get_prompt_box_height()).saturating_sub(top),
    }
}

/// The glints of the water in the accent color.
fn picture(window: &AppWindow, water: &Water) -> Image {
    let accent: slint::Color = window.global::<Theme>().get_accent().color();
    let (columns, rows): (usize, usize) = water.size();
    let mut pixels: SharedPixelBuffer<Rgba8Pixel> =
        SharedPixelBuffer::new(columns as u32, rows as u32);
    water.paint(
        [accent.red(), accent.green(), accent.blue()],
        pixels.make_mut_bytes(),
    );
    Image::from_rgba8(pixels)
}
