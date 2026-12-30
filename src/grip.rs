//! The hand on the koi: tells whether the mouse pressed its body and whether it then
//! carries, clicks or throws it. Everything is measured in logical pixels of the window.

use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent as WinitEvent};

/// Furthest the mouse may move for a press to still count as a click.
const CLICK_SLACK: f32 = 6.0;

/// Longest a press may last to still count as a click.
const CLICK_TIME: Duration = Duration::from_millis(250);

/// Time before the release over which the speed of a throw is measured.
const FLICK_TIME: Duration = Duration::from_millis(100);

/// What the hand did with the koi since the last frame.
#[derive(Clone, Copy)]
pub enum Grab {
    /// Nothing holds the koi.
    Free,
    /// One part of the koi, counted from the head, is carried to a point.
    Held((f32, f32), usize),
    /// The koi was clicked at a point.
    Clicked((f32, f32)),
    /// The koi was let go at a velocity, in pixels a second.
    Thrown((f32, f32)),
}

/// A part of the body that can be grabbed: its center and how far around it reaches.
pub type Part = ((f32, f32), f32);

/// A press that started on the koi.
struct Press {
    from: (f32, f32),
    since: Instant,
    part: usize,
    offset: (f32, f32),
    trail: Vec<(Instant, (f32, f32))>,
    dragged: bool,
    covers: bool,
}

/// Where the koi and the mouse are, and what one is doing to the other.
#[derive(Default)]
struct Hand {
    body: Vec<Part>,
    pointer: (f32, f32),
    press: Option<Press>,
    released: Option<Grab>,
}

/// Handle to the hand on the koi, which its clones share.
#[derive(Clone, Default)]
pub struct Grip(Rc<RefCell<Hand>>);

impl Grip {
    /// Keeps where the body of the koi is, from its head to its tail.
    pub fn set_body(&self, body: Vec<Part>) {
        self.0.borrow_mut().body = body;
    }

    /// Follows the mouse and tells whether the interface must not see the event, which
    /// is so for the presses and releases on a koi that swims on top of it.
    pub fn follow(&self, event: &WinitEvent, scale: f32, on_top: bool) -> bool {
        match event {
            WinitEvent::CursorMoved { position, .. } => {
                self.move_to((position.x as f32 / scale, position.y as f32 / scale));
                false
            }
            WinitEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => self.press(on_top),
            WinitEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => self.release(),
            WinitEvent::Focused(false) => {
                self.release();
                false
            }
            _ => false,
        }
    }

    /// What happened to the koi. A click or a throw is told only once.
    pub fn take(&self) -> Grab {
        let mut hand: RefMut<'_, Hand> = self.0.borrow_mut();
        if let Some(released) = hand.released.take() {
            return released;
        }
        let pointer: (f32, f32) = hand.pointer;
        match &hand.press {
            Some(press) if press.dragged || press.since.elapsed() > CLICK_TIME => Grab::Held(
                (pointer.0 + press.offset.0, pointer.1 + press.offset.1),
                press.part,
            ),
            _ => Grab::Free,
        }
    }

    /// Remembers where the mouse is and the way it came while it holds the koi.
    fn move_to(&self, point: (f32, f32)) {
        let mut hand: RefMut<'_, Hand> = self.0.borrow_mut();
        hand.pointer = point;
        let Some(press) = &mut hand.press else {
            return;
        };
        press.dragged |= (point.0 - press.from.0).hypot(point.1 - press.from.1) > CLICK_SLACK;
        press
            .trail
            .retain(|(time, _): &(Instant, (f32, f32))| time.elapsed() <= FLICK_TIME);
        press.trail.push((Instant::now(), point));
    }

    /// Takes hold of the koi if the mouse is over it.
    fn press(&self, on_top: bool) -> bool {
        let mut hand: RefMut<'_, Hand> = self.0.borrow_mut();
        let pointer: (f32, f32) = hand.pointer;
        let off = |&((x, y), _): &Part| (pointer.0 - x).hypot(pointer.1 - y);
        let touched: Option<(usize, (f32, f32))> = hand
            .body
            .iter()
            .enumerate()
            .filter(|&(_, part): &(usize, &Part)| off(part) <= part.1)
            .min_by(|first: &(usize, &Part), second: &(usize, &Part)| {
                off(first.1).total_cmp(&off(second.1))
            })
            .map(|(part, &(center, _)): (usize, &Part)| (part, center));
        let Some((part, center)) = touched else {
            return false;
        };
        hand.press = Some(Press {
            from: pointer,
            since: Instant::now(),
            part,
            offset: (center.0 - pointer.0, center.1 - pointer.1),
            trail: vec![(Instant::now(), pointer)],
            dragged: false,
            covers: on_top,
        });
        on_top
    }

    /// Lets the koi go, as a click or as a throw.
    fn release(&self) -> bool {
        let mut hand: RefMut<'_, Hand> = self.0.borrow_mut();
        let Some(press) = hand.press.take() else {
            return false;
        };
        let pointer: (f32, f32) = hand.pointer;
        hand.released = Some(if !press.dragged && press.since.elapsed() <= CLICK_TIME {
            Grab::Clicked(pointer)
        } else {
            Grab::Thrown(velocity(&press.trail, pointer))
        });
        press.covers
    }
}

/// How fast the mouse was moving when it stopped at `end`, from its latest way.
fn velocity(trail: &[(Instant, (f32, f32))], end: (f32, f32)) -> (f32, f32) {
    let Some(&(time, start)) = trail
        .iter()
        .find(|(time, _): &&(Instant, (f32, f32))| time.elapsed() <= FLICK_TIME)
    else {
        return (0.0, 0.0);
    };
    let seconds: f32 = time.elapsed().as_secs_f32().max(0.016);
    ((end.0 - start.0) / seconds, (end.1 - start.1) / seconds)
}
