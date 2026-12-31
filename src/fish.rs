//! Animation of the koi: it swims around the window without stopping, reads what the
//! window is doing to change its pace and colour, sends out waves while it talks and
//! leaves a wake in the water when it hurries. It can be grabbed by any part of its body,
//! dangled and thrown with the mouse, bouncing off the edges, and it never leaves the water. Its shape, markings, way of swimming and words follow what the
//! user chose. While the mini window is open it leaves the main window to swim over the
//! whole screen, and it comes up to the surface again when it returns.

use std::cell::{Ref, RefCell};
use std::f32::consts::{PI, TAU};
use std::fmt::Write;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use koi::look::{self, Layer, Look, Swimming};
use koi::settings::Settings;
use koi::speech::Speaker;
use koi::translation::translate;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel, Weak};

use crate::grip::{Grab, Grip, Part};
use crate::ripples::Ripples;
use crate::{
    AppWindow, ChatEntry, Chats, EntryKind, KoiShape, KoiTone, KoiWave, KoiWindow, LiveState,
    VoiceMode,
};

/// What a resting koi says when the user wrote nothing for it, separated by `|`.
const IDLE_PHRASES: &str = "Blub.|Nice water today.|I'm here if you need me.|Had some water today?";

/// Pause between two frames of the animation.
pub const FRAME: Duration = Duration::from_millis(33);

/// Least time between two frames of a koi at rest in a window without the focus,
/// which draws every other frame.
const BACKGROUND_FRAME: Duration = Duration::from_millis(50);

/// Time without activity after which the dynamic koi comes up.
const SURFACING_IDLE: Duration = Duration::from_secs(45);

/// Seconds the koi takes to come up to the surface.
const RISE_SECONDS: f32 = 1.8;

/// Seconds the koi takes to dive back under the interface.
const DIVE_SECONDS: f32 = 0.5;

/// How long a koi that returns to the main window stays on its way to the surface.
const EMERGING: Duration = Duration::from_millis(2600);

/// How much the koi swells halfway between the two layers.
const BREACH_SWELL: f32 = 0.22;

/// How long a new reminder is announced.
const REMINDER_TIME: Duration = Duration::from_secs(4);

/// Half width of the body where the tail fin starts.
const PEDUNCLE: f32 = 2.2;

/// Share of the spine that rounds the nose.
const NOSE: f32 = 0.17;

/// Points used to draw each side of the body.
const SEGMENTS: usize = 60;

/// Joints of the spine after the head.
const JOINTS: usize = 28;

/// Length of the spine, from the nose to the tail fin.
const LENGTH: f32 = 199.0;

/// Sharpest angle between two pieces of the spine.
const BEND: f32 = 0.19;

/// Distance kept from the edges when choosing where to swim.
const MARGIN: f32 = 90.0;

/// Extra distance kept from the bottom, where the prompt box is.
const PROMPT_MARGIN: f32 = 40.0;

/// Longest time spent heading to the same place, in seconds.
const PATIENCE: f32 = 9.0;

/// Sharpest turn of an unhurried swim, in radians per second.
const TURN: f32 = 0.85;

/// Seconds of the loop that greets a new chat.
const LOOP_SECONDS: f32 = 1.1;

/// Speed during that loop, which keeps it wide enough for the body to follow.
const LOOP_SPEED: f32 = 230.0;

/// Pause between two waves of the voice, in seconds.
const WAVE_PAUSE: f32 = 0.45;

/// Time that a wave stays on screen, in seconds.
const WAVE_SECONDS: f32 = 1.3;

/// Distance from the spine at which a wave of the voice appears.
const WAVE_START: f32 = 34.0;

/// Speed at which a wave of the voice moves away, in units a second.
const WAVE_SPEED: f32 = 42.0;

/// Points of the spine that a wave goes around.
const WAVE_JOINTS: usize = 16;

/// Points of the circle drawn around each of them.
const WAVE_CIRCLE: usize = 24;

/// Points used to draw each curve of a fin.
const CURVE_STEPS: usize = 20;

/// Seconds that the figure shakes when something fails.
const SHAKE_SECONDS: f32 = 0.7;

/// Speed above which the koi leaves a wake. A koi at rest stays below it, so that the
/// water can settle.
const WAKE_SPEED: f32 = 75.0;

/// Point of the spine where the wake starts.
const WAKE_ALONG: f32 = 0.8;

/// Sharpest turn while following the pointer, in radians per second.
const CHASE_TURN: f32 = 1.8;

/// Distance at which a place counts as reached along a set route.
const REACHED: f32 = 100.0;

/// Seconds that a speech bubble stays.
const BUBBLE_SECONDS: f32 = 4.0;

/// Shortest and longest pause between two phrases of a resting koi, in seconds.
const CHATTER: (f32, f32) = (20.0, 45.0);

/// Points used to draw each edge of the fin on the back.
const DORSAL_STEPS: usize = 24;

/// Points used to draw a spot or an eye.
const SPOT_STEPS: usize = 24;

/// Space kept between the outline of the koi and the edges, which covers its strokes.
const INSET: f32 = 3.0;

/// How quickly the water calms the swinging of a carried koi, per second.
const HELD_DRAG: f32 = 3.0;

/// Speed that the tail of a carried koi beats at, at least, as it struggles.
const STRUGGLE: f32 = 90.0;

/// Sharpest turn away from an edge that the koi ran into, in radians per second.
const VEER: f32 = 4.0;

/// Share of its speed that a thrown koi keeps when it hits an edge.
const BOUNCE: f32 = 0.7;

/// How quickly the water slows a thrown koi down, per second.
const WATER_DRAG: f32 = 1.4;

/// Speed below which a thrown koi swims on its own again.
const GLIDE_END: f32 = 70.0;

/// Fastest that the koi can be thrown.
const FASTEST_THROW: f32 = 1800.0;

/// Speed at which a clicked koi darts away.
const FLEE_SPEED: f32 = 520.0;

/// Swing of the tail of a clicked koi.
const FLICK_WAG: f32 = 18.0;

/// Sharpest turn of a thrown or fleeing koi, in radians per second.
const SWING: f32 = 14.0;

/// Fastest speed that the tail keeps up with.
const FASTEST_BEAT: f32 = 250.0;

/// How far past its flanks the koi can be grabbed.
const GRAB_SLACK: f32 = 8.0;

/// Places of the spots as the point of the spine, the offset across the body and the half
/// sizes along and across it. Offsets and widths are shares of the half width there.
const SPOTS: [(f32, f32, f32, f32); 10] = [
    (0.11, 0.1, 0.05, 0.55),
    (0.37, -0.25, 0.08, 0.6),
    (0.66, 0.15, 0.07, 0.65),
    (0.25, 0.4, 0.045, 0.4),
    (0.52, 0.35, 0.04, 0.4),
    (0.5, -0.45, 0.035, 0.35),
    (0.8, -0.2, 0.04, 0.5),
    (0.18, -0.45, 0.035, 0.35),
    (0.74, -0.45, 0.03, 0.35),
    (0.33, 0.55, 0.03, 0.3),
];

/// Measures that the traits chosen by the user give to the koi.
#[derive(Clone, Copy)]
struct Build {
    body: f32,
    fin: f32,
    tail: f32,
    whiskers: f32,
    eyes: f32,
    spots: usize,
    spot_size: f32,
}

impl Build {
    /// The measures of a look.
    fn of(koi: &Look) -> Self {
        let share: f32 = (koi.markings - 1) as f32 / 99.0;
        Self {
            body: look::between(koi.girth, 11.0, 20.0, 32.0),
            fin: look::between(koi.fins, 0.5, 1.0, 2.0),
            tail: look::between(koi.tail, 0.5, 1.0, 2.1),
            whiskers: look::between(koi.whiskers, 0.0, 1.0, 1.8),
            eyes: look::between(koi.eyes, 0.0, 3.6, 5.5),
            spots: (share * SPOTS.len() as f32).ceil() as usize,
            spot_size: 0.7 + 0.5 * share,
        }
    }
}

/// What the assistant is doing, as far as the window can tell.
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Resting,
    Listening,
    Thinking,
    Speaking,
    Asking,
    Failing,
    Reminding,
}

impl Mood {
    /// How fast the koi swims in this mood, compared with resting.
    fn pace(self) -> f32 {
        match self {
            Mood::Resting => 1.0,
            Mood::Listening => 0.45,
            Mood::Thinking => 2.6,
            Mood::Speaking => 0.8,
            Mood::Asking => 0.35,
            Mood::Failing => 0.15,
            Mood::Reminding => 1.4,
        }
    }

    /// Colors that the koi wears in this mood.
    fn tone(self) -> KoiTone {
        match self {
            Mood::Asking => KoiTone::Asking,
            Mood::Failing => KoiTone::Failing,
            _ => KoiTone::Normal,
        }
    }
}

/// Source of the random places where the koi swims to.
struct Chance(u64);

impl Chance {
    /// A source that differs from one start to the next.
    fn new() -> Self {
        let seed: u64 = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |age: Duration| age.as_nanos() as u64);
        Self(seed | 1)
    }

    /// A number between `low` and `high`.
    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        low + (high - low).max(0.0) * (self.0 % 10_000) as f32 / 10_000.0
    }
}

/// The body in the water: a chain of joints that follows a wandering head.
struct Swimmer {
    joints: Vec<(f32, f32)>,
    heading: f32,
    turn: f32,
    speed: f32,
    stroke: f32,
    wag: f32,
    target: (f32, f32),
    chasing: f32,
    looping: f32,
    corner: usize,
    flight: Option<(f32, f32)>,
    limp: bool,
    velocities: Vec<(f32, f32)>,
    chance: Chance,
}

impl Swimmer {
    /// A koi swimming to the right near the middle of the window.
    fn new() -> Self {
        let head: (f32, f32) = (420.0, 260.0);
        let joints: Vec<(f32, f32)> = (0..=JOINTS)
            .map(|joint: usize| (head.0 - joint as f32 * LENGTH / JOINTS as f32, head.1))
            .collect();
        Self {
            joints,
            heading: 0.0,
            turn: 0.0,
            speed: 40.0,
            stroke: 0.0,
            wag: 5.0,
            target: head,
            chasing: PATIENCE,
            looping: 0.0,
            corner: 0,
            flight: None,
            limp: false,
            velocities: vec![(0.0, 0.0); JOINTS + 1],
            chance: Chance::new(),
        }
    }

    /// Moves `step` seconds on, inside a field of the given size.
    fn swim(&mut self, step: f32, time: f32, pace: f32, field: (f32, f32), route: Route) {
        let (mut wanted_turn, mut wanted_speed): (f32, f32) =
            self.head_for(step, time, field, route);
        wanted_speed *= pace;
        wanted_turn *= pace.max(1.0);
        let mut agility: f32 = 1.8;
        if self.looping > 0.0 {
            self.looping -= step;
            (wanted_turn, wanted_speed, agility) = (TAU / LOOP_SECONDS, LOOP_SPEED, 12.0);
        }
        self.turn += (wanted_turn - self.turn) * (step * agility).min(1.0);
        self.speed += (wanted_speed - self.speed) * (step * agility.max(1.5)).min(1.0);
        self.heading += self.turn * step;
        let (x, y): (f32, f32) = self.joints[0];
        self.joints[0] = (
            x + self.heading.cos() * self.speed * step,
            y + self.heading.sin() * self.speed * step,
        );
        self.follow_from(0);
        self.beat(step, self.speed);
    }

    /// Moves the tail to the rhythm of a speed.
    fn beat(&mut self, step: f32, speed: f32) {
        self.stroke += (1.2 + speed.min(FASTEST_BEAT) * 0.07) * step;
        self.wag += (2.0 + speed.min(120.0) * 0.06 - self.wag) * (step * 2.0).min(1.0);
    }

    /// Stops swimming and lets the body hang loose.
    fn go_limp(&mut self) {
        if self.limp {
            return;
        }
        self.limp = true;
        self.looping = 0.0;
        self.flight = None;
        self.turn = 0.0;
        self.velocities.fill((0.0, 0.0));
    }

    /// Carries one joint to `place`, inside the field, with the rest of the body swinging
    /// from it.
    fn carry(&mut self, step: f32, joint: usize, place: (f32, f32), field: (f32, f32)) {
        self.go_limp();
        let place: (f32, f32) = (
            place.0.clamp(0.0, field.0.max(0.0)),
            place.1.clamp(0.0, field.1.max(0.0)),
        );
        self.drift(step, HELD_DRAG);
        self.joints[joint] = place;
        self.follow_from(joint);
        self.align();
        self.beat(step, self.speed.max(STRUGGLE));
    }

    /// Lets the loose body slide on its own momentum.
    fn tumble(&mut self, step: f32) {
        self.drift(step, WATER_DRAG);
        self.follow_from(JOINTS / 2);
        self.align();
        self.beat(step, self.speed);
    }

    /// Moves every joint by its own velocity, which the water slows down.
    fn drift(&mut self, step: f32, drag: f32) {
        let slowing: f32 = (-drag * step).exp();
        for (joint, velocity) in self.joints.iter_mut().zip(&self.velocities) {
            joint.0 += velocity.0 * slowing * step;
            joint.1 += velocity.1 * slowing * step;
        }
    }

    /// Turns the heading to where the nose of the loose body points.
    fn align(&mut self) {
        let (nose, neck): ((f32, f32), (f32, f32)) = (self.joints[0], self.joints[1]);
        self.heading = (nose.1 - neck.1).atan2(nose.0 - neck.0);
    }

    /// Takes the velocity of every joint from the way it came since `before`, turning the
    /// whole koi back if it was thrown into an edge that `push` moved it away from. Tells
    /// whether it bounced.
    fn keep_momentum(
        &mut self,
        step: f32,
        before: &[(f32, f32)],
        push: (f32, f32),
        held: bool,
    ) -> bool {
        let step: f32 = step.max(f32::EPSILON);
        let ways: Vec<(f32, f32)> = self
            .joints
            .iter()
            .zip(before)
            .map(|(now, then): (&(f32, f32), &(f32, f32))| {
                (
                    (now.0 - push.0 - then.0) / step,
                    (now.1 - push.1 - then.1) / step,
                )
            })
            .collect();
        let mean: (f32, f32) = average(&ways);
        let across: bool = !held && mean.0 * push.0 < 0.0;
        let down: bool = !held && mean.1 * push.1 < 0.0;
        let kick: (f32, f32) = (
            if across {
                -(1.0 + BOUNCE) * mean.0
            } else {
                push.0 / step
            },
            if down {
                -(1.0 + BOUNCE) * mean.1
            } else {
                push.1 / step
            },
        );
        self.velocities = ways
            .into_iter()
            .map(|(x, y): (f32, f32)| capped((x + kick.0, y + kick.1)))
            .collect();
        let momentum: (f32, f32) = average(&self.velocities);
        self.speed = momentum.0.hypot(momentum.1);
        if !held && self.speed < GLIDE_END {
            self.limp = false;
            self.chasing = PATIENCE;
        }
        (across || down) && self.speed >= GLIDE_END
    }

    /// Lets go of the koi at a velocity, no faster than it can be thrown, keeping the swing
    /// that its body already had.
    fn throw(&mut self, velocity: (f32, f32)) {
        self.go_limp();
        let velocity: (f32, f32) = capped(velocity);
        let mean: (f32, f32) = average(&self.velocities);
        for swing in &mut self.velocities {
            *swing = (velocity.0 + swing.0 - mean.0, velocity.1 + swing.1 - mean.1);
        }
    }

    /// Darts away from `place` with a flick of the tail.
    fn flee(&mut self, place: (f32, f32)) {
        let head: (f32, f32) = self.joints[0];
        let away: f32 = if distance(head, place) > 1.0 {
            (head.1 - place.1).atan2(head.0 - place.0)
        } else {
            self.heading
        };
        self.looping = 0.0;
        self.limp = false;
        self.flight = Some((away.cos() * FLEE_SPEED, away.sin() * FLEE_SPEED));
        self.wag = FLICK_WAG;
    }

    /// Lets a fleeing koi dart through the water until it is slow enough to swim again.
    fn glide(&mut self, step: f32, velocity: (f32, f32)) {
        let (x, y): (f32, f32) = self.joints[0];
        let slowing: f32 = (-WATER_DRAG * step).exp();
        let velocity: (f32, f32) = (velocity.0 * slowing, velocity.1 * slowing);
        self.face(velocity, step * SWING);
        self.speed = velocity.0.hypot(velocity.1);
        self.joints[0] = (x + velocity.0 * step, y + velocity.1 * step);
        self.follow_from(0);
        self.beat(step, self.speed);
        if self.speed < GLIDE_END {
            self.flight = None;
            self.turn = 0.0;
            self.chasing = PATIENCE;
        } else {
            self.flight = Some(velocity);
        }
    }

    /// Turns a fleeing koi back from the edges that `push` moved it away from. Tells
    /// whether it was heading into one.
    fn rebound(&mut self, push: (f32, f32)) -> bool {
        let Some((mut across, mut down)) = self.flight else {
            return false;
        };
        let into: (bool, bool) = (across * push.0 < 0.0, down * push.1 < 0.0);
        if into.0 {
            across *= -BOUNCE;
        }
        if into.1 {
            down *= -BOUNCE;
        }
        self.flight = Some((across, down));
        into.0 || into.1
    }

    /// Turns a swimming koi towards the middle after it ran into an edge.
    fn veer(&mut self, step: f32, field: (f32, f32)) {
        let (x, y): (f32, f32) = self.joints[0];
        self.face((field.0 / 2.0 - x, field.1 / 2.0 - y), step * VEER);
        self.chasing = PATIENCE;
    }

    /// Moves the whole koi as little as needed for all of its outline to fit in the field,
    /// and tells how far it moved.
    fn keep_inside(
        &mut self,
        build: Build,
        puff: f32,
        shake: f32,
        field: (f32, f32),
    ) -> (f32, f32) {
        let (mut low, mut high): ((f32, f32), (f32, f32)) =
            ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for (x, y) in self.outline(build, puff, shake) {
            low = (low.0.min(x), low.1.min(y));
            high = (high.0.max(x), high.1.max(y));
        }
        let push: (f32, f32) = (
            push_inside(low.0, high.0, field.0),
            push_inside(low.1, high.1, field.1),
        );
        for joint in &mut self.joints {
            *joint = (joint.0 + push.0, joint.1 + push.1);
        }
        push
    }

    /// Points around everything that sticks out of the koi.
    fn outline(&self, build: Build, puff: f32, shake: f32) -> Vec<(f32, f32)> {
        let mut points: Vec<(f32, f32)> = self.place(body_points(build.body), puff, shake);
        for side in [1.0, -1.0] {
            let front: Vec<(f32, f32)> = front_fin_points(side, self.flap(), build);
            let middle: Vec<(f32, f32)> = middle_fin_points(side, self.flap(), build);
            points.extend(self.place(front, puff, shake));
            points.extend(self.place(middle, puff, shake));
            points.extend(self.place_tail(tail_lobe_points(side), build, puff, shake));
        }
        points.extend(self.place_tail(tail_veil_points(), build, puff, shake));
        points.extend(self.whisker_lines(build, puff, shake).concat());
        points
    }

    /// Moves the whole koi and the place it heads to.
    fn shift(&mut self, (across, down): (f32, f32)) {
        for joint in &mut self.joints {
            *joint = (joint.0 + across, joint.1 + down);
        }
        self.target = (self.target.0 + across, self.target.1 + down);
    }

    /// Turns the head towards a direction, by `most` radians at most.
    fn face(&mut self, direction: (f32, f32), most: f32) {
        let bearing: f32 = direction.1.atan2(direction.0);
        self.heading += wrap(bearing - self.heading).clamp(-most, most);
    }

    /// Where the body can be grabbed, from the head to the tail.
    fn parts(&self, build: Build) -> impl Iterator<Item = Part> {
        (0..=JOINTS).map(move |joint: usize| {
            let along: f32 = joint as f32 / JOINTS as f32;
            (
                self.spine(along),
                half_width(along, build.body) + GRAB_SLACK,
            )
        })
    }

    /// Turn and speed wanted to follow the chosen way of swimming.
    fn head_for(&mut self, step: f32, time: f32, field: (f32, f32), route: Route) -> (f32, f32) {
        let head: (f32, f32) = self.joints[0];
        let mut sharpest: f32 = TURN;
        match (route.swimming, route.pointer) {
            (Swimming::Circles, _) => {
                let center: (f32, f32) = (field.0 / 2.0, (field.1 - PROMPT_MARGIN) / 2.0);
                let radius: f32 = field.0.min(field.1) * 0.3;
                let angle: f32 = (head.1 - center.1).atan2(head.0 - center.0) + 0.6;
                self.target = (
                    center.0 + angle.cos() * radius,
                    center.1 + angle.sin() * radius,
                );
            }
            (Swimming::Edges, _) => {
                let (right, bottom): (f32, f32) =
                    (field.0 - MARGIN, field.1 - MARGIN - PROMPT_MARGIN);
                let corners: [(f32, f32); 4] = [
                    (MARGIN, MARGIN),
                    (right, MARGIN),
                    (right, bottom),
                    (MARGIN, bottom),
                ];
                if distance(head, corners[self.corner]) < REACHED {
                    self.corner = (self.corner + 1) % corners.len();
                }
                self.target = corners[self.corner];
            }
            (Swimming::Pointer, Some(pointer)) => {
                self.target = pointer;
                sharpest = CHASE_TURN;
            }
            _ => {
                self.chasing += step;
                if distance(head, self.target) < 70.0 || self.chasing > PATIENCE {
                    self.chasing = 0.0;
                    self.target = self.pick(head, field);
                }
            }
        }
        let ahead: (f32, f32) = (
            head.0 + self.heading.cos() * MARGIN,
            head.1 + self.heading.sin() * MARGIN,
        );
        let nearing: bool = ahead.0 < MARGIN / 2.0
            || ahead.1 < MARGIN / 2.0
            || ahead.0 > field.0 - MARGIN / 2.0
            || ahead.1 > field.1 - MARGIN / 2.0;
        if nearing && route.swimming != Swimming::Pointer {
            sharpest = CHASE_TURN;
        }
        let bearing: f32 = (self.target.1 - head.1).atan2(self.target.0 - head.0);
        let turn: f32 = (wrap(bearing - self.heading) * 1.4).clamp(-sharpest, sharpest);
        let burst: f32 = (0.5 + 0.5 * (time * 1.3).sin()).powi(3);
        (turn, 30.0 + 26.0 * burst)
    }

    /// A place inside the field, far enough from the head to be worth the swim.
    fn pick(&mut self, head: (f32, f32), field: (f32, f32)) -> (f32, f32) {
        let far: f32 = field.0.min(field.1) * 0.4;
        let mut place: (f32, f32) = head;
        for _ in 0..20 {
            place = (
                self.chance.between(MARGIN, field.0 - MARGIN),
                self.chance
                    .between(MARGIN, field.1 - MARGIN - PROMPT_MARGIN),
            );
            if distance(head, place) >= far {
                break;
            }
        }
        place
    }

    /// Drags every joint after the one that leads it, towards both ends of the spine from
    /// `root`, without letting the spine kink.
    fn follow_from(&mut self, root: usize) {
        let mut previous: f32 = match root {
            0 => self.heading,
            _ => self.direction(root, root - 1),
        };
        for joint in root + 1..=JOINTS {
            previous = self.hang(joint, joint - 1, previous);
        }
        if root == 0 {
            return;
        }
        let mut previous: f32 = if root < JOINTS {
            self.direction(root, root + 1)
        } else {
            self.direction(root - 1, root)
        };
        for joint in (0..root).rev() {
            previous = self.hang(joint, joint + 1, previous);
        }
    }

    /// Angle that looks from one joint to another.
    fn direction(&self, from: usize, to: usize) -> f32 {
        let (from, to): ((f32, f32), (f32, f32)) = (self.joints[from], self.joints[to]);
        (to.1 - from.1).atan2(to.0 - from.0)
    }

    /// Pulls a joint behind its `leader`, bending no more than allowed from the `previous`
    /// piece of the spine, and returns the angle of the new one.
    fn hang(&mut self, joint: usize, leader: usize, previous: f32) -> f32 {
        let length: f32 = LENGTH / JOINTS as f32;
        let pull: f32 = self.direction(joint, leader);
        let angle: f32 = previous + wrap(pull - previous).clamp(-BEND, BEND);
        let ahead: (f32, f32) = self.joints[leader];
        self.joints[joint] = (
            ahead.0 - angle.cos() * length,
            ahead.1 - angle.sin() * length,
        );
        angle
    }

    /// Point of the spine at `along`, from 0 at the nose to 1 at the tail, waving more
    /// towards the tail.
    fn spine(&self, along: f32) -> (f32, f32) {
        let place: f32 = along.clamp(0.0, 1.0) * JOINTS as f32;
        let joint: usize = (place as usize).min(JOINTS - 1);
        let past: f32 = place - joint as f32;
        let (ahead, behind): ((f32, f32), (f32, f32)) =
            (self.joints[joint], self.joints[joint + 1]);
        let (x, y): (f32, f32) = (ahead.0 - behind.0, ahead.1 - behind.1);
        let size: f32 = x.hypot(y).max(f32::EPSILON);
        let wave: f32 = (self.stroke - along * 3.4).sin() * self.wag * along * along;
        (
            ahead.0 - x * past - y / size * wave,
            ahead.1 - y * past + x / size * wave,
        )
    }

    /// Point of the spine at `along` and the unit vector that looks towards the nose.
    fn frame(&self, along: f32) -> ((f32, f32), (f32, f32)) {
        let ahead: (f32, f32) = self.spine(along - 0.035);
        let behind: (f32, f32) = self.spine(along + 0.035);
        let (x, y): (f32, f32) = (ahead.0 - behind.0, ahead.1 - behind.1);
        let size: f32 = x.hypot(y).max(f32::EPSILON);
        (self.spine(along), (x / size, y / size))
    }

    /// Point at `along` the spine, moved `aside` of it.
    fn at(&self, along: f32, aside: f32) -> (f32, f32) {
        let ((x, y), (ahead_x, ahead_y)) = self.frame(along);
        (x - ahead_y * aside, y + ahead_x * aside)
    }

    /// Every part of the koi, widened by `puff` and moved by `shake`.
    fn shape(&self, build: Build, puff: f32, shake: f32) -> KoiShape {
        KoiShape {
            fins: self.fins(build, puff, shake).into(),
            rays: self.rays(build, puff, shake).into(),
            whiskers: self.whiskers(build, puff, shake).into(),
            body: self.body(build, puff, shake).into(),
            spots: self.spots(build, puff, shake).into(),
            dorsal: self.dorsal(build, puff, shake).into(),
            eyes: self.eyes(build, 0.095, 0.68, 1.0, puff, shake).into(),
            pupils: self.eyes(build, 0.087, 0.72, 0.55, puff, shake).into(),
        }
    }

    /// Points given along and aside of the spine, placed in the water.
    fn place(&self, points: Vec<(f32, f32)>, puff: f32, shake: f32) -> Vec<(f32, f32)> {
        points
            .into_iter()
            .map(|(along, aside): (f32, f32)| {
                let (x, y): (f32, f32) = self.at(along, aside * puff);
                (x + shake, y)
            })
            .collect()
    }

    /// Points given past the end of the spine and aside of it, sized by the tail trait.
    fn place_tail(
        &self,
        points: Vec<(f32, f32)>,
        build: Build,
        puff: f32,
        shake: f32,
    ) -> Vec<(f32, f32)> {
        let (_, (ahead_x, ahead_y)): ((f32, f32), (f32, f32)) = self.frame(0.95);
        let tip: (f32, f32) = self.spine(1.0);
        points
            .into_iter()
            .map(|(past, aside): (f32, f32)| {
                let aside: f32 = aside * puff * build.tail;
                let past: f32 = past * build.tail;
                (
                    tip.0 - ahead_x * past - ahead_y * aside + shake,
                    tip.1 - ahead_y * past + ahead_x * aside,
                )
            })
            .collect()
    }

    /// How far the tips of the fins are from their resting place.
    fn flap(&self) -> f32 {
        (self.stroke * 0.5).sin() * 2.5
    }

    /// Closed path of the body and the two solid lobes of the tail.
    fn body(&self, build: Build, puff: f32, shake: f32) -> String {
        let mut commands: String = String::new();
        add(
            &mut commands,
            self.place(body_points(build.body), puff, shake),
        );
        for side in [1.0, -1.0] {
            add(
                &mut commands,
                self.place_tail(tail_lobe_points(side), build, puff, shake),
            );
        }
        commands
    }

    /// Closed paths of the see-through fins: two pairs on the sides and the veil of the
    /// tail.
    fn fins(&self, build: Build, puff: f32, shake: f32) -> String {
        let mut commands: String = String::new();
        for side in [1.0, -1.0] {
            for points in [
                front_fin_points(side, self.flap(), build),
                middle_fin_points(side, self.flap(), build),
            ] {
                add(&mut commands, self.place(points, puff, shake));
            }
        }
        add(
            &mut commands,
            self.place_tail(tail_veil_points(), build, puff, shake),
        );
        commands
    }

    /// Open paths of the rays that stiffen the side fins.
    fn rays(&self, build: Build, puff: f32, shake: f32) -> String {
        let mut commands: String = String::new();
        for side in [1.0, -1.0] {
            for ray in fin_rays(side, build) {
                add_line(&mut commands, &self.place(curves(&[ray]), puff, shake));
            }
        }
        commands
    }

    /// Closed path of the fin on the back, a crest that sways along the spine.
    fn dorsal(&self, build: Build, puff: f32, shake: f32) -> String {
        let edge = |step: usize, share: f32| -> (f32, f32) {
            let done: f32 = step as f32 / DORSAL_STEPS as f32;
            let along: f32 = 0.34 + done * 0.42;
            let height: f32 = (PI * done.powf(0.7)).sin().max(0.0) * 3.6 * build.fin;
            let sway: f32 = (self.stroke - along * 5.0).sin() * 1.4;
            (along, sway + height * share)
        };
        let points: Vec<(f32, f32)> = (0..=DORSAL_STEPS)
            .map(|step: usize| edge(step, 0.9))
            .chain(
                (0..=DORSAL_STEPS)
                    .rev()
                    .map(|step: usize| edge(step, -0.15)),
            )
            .collect();
        let mut commands: String = String::new();
        add(&mut commands, self.place(points, puff, shake));
        commands
    }

    /// Open paths of the barbels at the mouth.
    fn whiskers(&self, build: Build, puff: f32, shake: f32) -> String {
        let mut commands: String = String::new();
        for line in self.whisker_lines(build, puff, shake) {
            add_line(&mut commands, &line);
        }
        commands
    }

    /// Points of the two pairs of barbels at the mouth, or none when the user wants a koi
    /// without them.
    fn whisker_lines(&self, build: Build, puff: f32, shake: f32) -> Vec<Vec<(f32, f32)>> {
        let mut lines: Vec<Vec<(f32, f32)>> = Vec::new();
        let length: f32 = build.whiskers;
        if length <= 0.0 {
            return lines;
        }
        let nose: (f32, f32) = self.at(0.03, 0.0);
        let neck: (f32, f32) = self.at(0.1, 0.0);
        let size: f32 = distance(neck, nose).max(f32::EPSILON);
        let (ahead_x, ahead_y): (f32, f32) = ((nose.0 - neck.0) / size, (nose.1 - neck.1) / size);
        let width: f32 = half_width(0.04, build.body);
        let sway: f32 = (self.stroke * 0.7).sin() * 2.0;
        for side in [1.0, -1.0] {
            let point = |forward: f32, aside: f32| -> (f32, f32) {
                let aside: f32 = side * aside * puff;
                (
                    nose.0 + ahead_x * forward - ahead_y * aside + shake,
                    nose.1 + ahead_y * forward + ahead_x * aside,
                )
            };
            let long: [(f32, f32); 4] = [
                point(-3.0, width * 0.8),
                point(8.0 * length, width + 5.0 * length),
                point(2.0 * length, width + 15.0 * length),
                point(-13.0 * length, width + (19.0 + sway) * length),
            ];
            let short: [(f32, f32); 4] = [
                point(2.0, width * 0.4),
                point(2.0 + 9.0 * length, width * 0.6),
                point(2.0 + 10.0 * length, width * 0.6 + 4.0 * length),
                point(
                    2.0 + 7.0 * length,
                    width * 0.6 + (9.0 + sway * 0.5) * length,
                ),
            ];
            lines.push(curves(&[long]));
            lines.push(curves(&[short]));
        }
        lines
    }

    /// Closed paths of a circle on each side of the head, placed at `along` the spine and
    /// at a `share` of the half width of the eyes, with a `scale` of the size of an eye.
    fn eyes(
        &self,
        build: Build,
        along: f32,
        share: f32,
        scale: f32,
        puff: f32,
        shake: f32,
    ) -> String {
        let mut commands: String = String::new();
        let radius: f32 = build.eyes * scale;
        if radius <= 0.0 {
            return commands;
        }
        let aside: f32 = half_width(0.095, build.body) * share * puff;
        for side in [1.0, -1.0] {
            let (x, y): (f32, f32) = self.at(along, side * aside);
            let circle: Vec<(f32, f32)> = (0..SPOT_STEPS)
                .map(|step: usize| {
                    let angle: f32 = step as f32 / SPOT_STEPS as f32 * TAU;
                    (x + angle.cos() * radius + shake, y + angle.sin() * radius)
                })
                .collect();
            add(&mut commands, circle);
        }
        commands
    }

    /// Closed paths of the spots on the back, which bend with the body.
    fn spots(&self, build: Build, puff: f32, shake: f32) -> String {
        let mut commands: String = String::new();
        for &(along, offset, length, width) in SPOTS.iter().take(build.spots) {
            let points: Vec<(f32, f32)> = (0..SPOT_STEPS)
                .map(|step: usize| {
                    let angle: f32 = step as f32 / SPOT_STEPS as f32 * TAU;
                    let ragged: f32 = 1.0 + 0.22 * (angle * 3.0 + along * 20.0).sin();
                    let place: f32 = along + angle.cos() * length * build.spot_size * ragged;
                    let share: f32 = (offset + angle.sin() * width * build.spot_size * ragged)
                        .clamp(-0.95, 0.95);
                    let (x, y): (f32, f32) =
                        self.at(place, share * half_width(place, build.body) * puff);
                    (x + shake, y)
                })
                .collect();
            add(&mut commands, points);
        }
        commands
    }
}

/// The chosen way of swimming and where the pointer is, in the coordinates of the water.
#[derive(Clone, Copy)]
struct Route {
    swimming: Swimming,
    pointer: Option<(f32, f32)>,
}

/// Words in a bubble over the koi.
struct Bubble {
    words: String,
    age: f32,
}

/// One wave of the voice, spreading from around the whole koi.
struct Wave {
    age: f32,
}

impl Wave {
    /// The ring as the window draws it: the rounded outline that keeps a distance from
    /// every point of the spine, so it follows the koi as it swims.
    fn shape(&self, spine: &[(f32, f32)]) -> KoiWave {
        let radius: f32 = WAVE_START + self.age * WAVE_SPEED;
        let around: Vec<(f32, f32)> = spine
            .iter()
            .flat_map(|center: &(f32, f32)| circle(*center, radius))
            .collect();
        let mut outline: String = String::new();
        add(&mut outline, convex_hull(around));
        KoiWave {
            outline: outline.into(),
            fade: self.age / WAVE_SECONDS,
        }
    }
}

/// Points evenly placed on a circle.
fn circle(center: (f32, f32), radius: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..WAVE_CIRCLE).map(move |index: usize| {
        let angle: f32 = index as f32 / WAVE_CIRCLE as f32 * TAU;
        (
            center.0 + angle.cos() * radius,
            center.1 + angle.sin() * radius,
        )
    })
}

/// The corners of the smallest convex outline that holds all the points, in order.
fn convex_hull(mut points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    points.sort_by(|first: &(f32, f32), second: &(f32, f32)| {
        first
            .0
            .total_cmp(&second.0)
            .then(first.1.total_cmp(&second.1))
    });
    let mut hull: Vec<(f32, f32)> = half_hull(points.iter().copied());
    hull.extend(half_hull(points.iter().rev().copied()));
    hull
}

/// One side of the convex outline of points sorted from one end to the other, without its
/// last corner, which opens the other side.
fn half_hull(points: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    let mut corners: Vec<(f32, f32)> = Vec::new();
    for point in points {
        while let [.., before, last] = corners[..]
            && (last.0 - before.0) * (point.1 - before.1)
                <= (last.1 - before.1) * (point.0 - before.0)
        {
            corners.pop();
        }
        corners.push(point);
    }
    corners.pop();
    corners
}

/// What one frame looks like. `waves` is `None` when they did not change.
struct Pose {
    shape: KoiShape,
    waves: Option<Vec<KoiWave>>,
    tone: KoiTone,
}

/// Everything that changes from one frame to the next.
pub struct Animation {
    speaker: Speaker,
    ripples: Ripples,
    grip: Grip,
    started: Instant,
    previous: Instant,
    mood: Mood,
    mood_since: Instant,
    swimmer: Swimmer,
    pace: f32,
    loudness: f32,
    waves: Vec<Wave>,
    waves_shown: bool,
    next_wave: f32,
    leaving: bool,
    entries: usize,
    reminded: Option<Instant>,
    settings: Rc<RefCell<Settings>>,
    chance: Chance,
    bubble: Option<Bubble>,
    silence: f32,
    surface: f32,
    away: bool,
    crossed: (f32, f32),
    emerging: Option<Instant>,
}

impl Animation {
    /// A koi at rest, as the settings describe it.
    pub fn new(
        speaker: Speaker,
        ripples: Ripples,
        grip: Grip,
        settings: Rc<RefCell<Settings>>,
    ) -> Self {
        let now: Instant = Instant::now();
        Self {
            speaker,
            ripples,
            grip,
            started: now,
            previous: now,
            mood: Mood::Resting,
            mood_since: now,
            swimmer: Swimmer::new(),
            pace: Mood::Resting.pace(),
            loudness: 0.0,
            waves: Vec::new(),
            waves_shown: false,
            next_wave: 0.0,
            leaving: false,
            entries: 0,
            reminded: None,
            settings,
            chance: Chance::new(),
            bubble: None,
            silence: CHATTER.0,
            surface: 0.0,
            away: false,
            crossed: (0.0, 0.0),
            emerging: None,
        }
    }

    /// Advances to the present and hands the new shapes to the window that the koi swims
    /// in, unless nobody would see the difference.
    fn draw(&mut self, window: &AppWindow, screen: &KoiWindow) {
        let now: Instant = Instant::now();
        let away: bool = screen.get_covering();
        if away != self.away {
            self.cross(window, screen, away, now);
        }
        if away {
            self.draw_on_screen(window, screen, now);
        } else if !self.can_wait(window, now) {
            self.draw_in_app(window, now);
        }
    }

    /// Takes the koi from the main window to the whole screen or back, keeping its place
    /// on the desktop. On its way back it starts under the interface and comes up.
    fn cross(&mut self, window: &AppWindow, screen: &KoiWindow, away: bool, now: Instant) {
        self.away = away;
        let unit: f32 = window.get_koi_field_unit().max(f32::EPSILON);
        if away {
            self.crossed = app_on_screen(window, screen)
                .map_or((0.0, 0.0), |(across, down): (f32, f32)| {
                    (across / unit, down / unit)
                });
            self.swimmer.shift(self.crossed);
        } else {
            self.swimmer.shift((-self.crossed.0, -self.crossed.1));
        }
        self.swimmer.limp = false;
        self.swimmer.flight = None;
        if away {
            window.set_koi_shape(KoiShape::default());
            window.set_koi_bubble(Default::default());
            window.set_koi_waves(Default::default());
            self.grip.set_body(Vec::new());
        } else {
            screen.set_koi_shape(KoiShape::default());
            screen.set_koi_bubble(Default::default());
            screen.set_koi_waves(Default::default());
            self.surface = 0.0;
            self.emerging = Some(now);
            self.splash(window);
        }
    }

    /// Draws one frame of the koi over the whole screen, where the hand cannot reach it.
    fn draw_on_screen(&mut self, window: &AppWindow, screen: &KoiWindow, now: Instant) {
        let field: (f32, f32) = (screen.get_koi_field_width(), screen.get_koi_field_height());
        screen.set_koi_unit(window.get_koi_field_unit());
        self.advance(window, field, now, Grab::Free);
        let pose: Pose = self.pose((now - self.mood_since).as_secs_f32());
        screen.set_koi_shape(pose.shape);
        screen.set_koi_bubble(self.words().into());
        let (x, y): (f32, f32) = self.swimmer.joints[0];
        screen.set_koi_head_x(x);
        screen.set_koi_head_y(y);
        if let Some(waves) = pose.waves {
            screen.set_koi_waves(ModelRc::new(VecModel::from(waves)));
        }
        screen.set_koi_tone(pose.tone);
    }

    /// Draws one frame of the koi in the main window.
    fn draw_in_app(&mut self, window: &AppWindow, now: Instant) {
        let field: (f32, f32) = (window.get_koi_field_width(), window.get_koi_field_height());
        let grab: Grab = in_water(window, self.grip.take());
        if self.advance(window, field, now, grab) {
            self.splash(window);
        }
        self.keep_body(window);
        self.leave_wake(window);
        let pose: Pose = self.pose((now - self.mood_since).as_secs_f32());
        window.set_koi_shape(pose.shape);
        window.set_koi_bubble(self.words().into());
        let (x, y): (f32, f32) = self.swimmer.joints[0];
        window.set_koi_head_x(x);
        window.set_koi_head_y(y);
        if let Some(waves) = pose.waves {
            window.set_koi_waves(ModelRc::new(VecModel::from(waves)));
        }
        window.set_koi_tone(pose.tone);
        window.set_koi_surface(smooth(self.surface));
    }

    /// What the bubble over the koi says, if anything.
    fn words(&self) -> &str {
        self.bubble
            .as_ref()
            .map_or("", |bubble: &Bubble| bubble.words.as_str())
    }

    /// Swims inside `field` and ages the voice, following what `window` is doing and
    /// what the hand did, in the coordinates of the water. Tells whether a thrown koi
    /// hit an edge.
    fn advance(&mut self, window: &AppWindow, field: (f32, f32), now: Instant, grab: Grab) -> bool {
        let step: f32 = (now - self.previous).as_secs_f32().min(0.1);
        let time: f32 = (now - self.started).as_secs_f32();
        self.previous = now;

        let mood: Mood = self.observe(window, now);
        if mood != self.mood {
            self.mood = mood;
            self.mood_since = now;
            self.react();
        }
        self.chatter(step);
        self.pace += (mood.pace() - self.pace) * (step * 2.0).min(1.0);
        let heard: f32 = loudness_of(window, mood, time);
        self.loudness += (heard - self.loudness) * (step * 8.0).min(1.0);
        let leaving: bool = window.global::<Chats>().get_leaving();
        if leaving && !self.leaving {
            self.swimmer.looping = LOOP_SECONDS;
        }
        self.leaving = leaving;
        let (swimming, speed): (Swimming, f32) = {
            let settings: Ref<'_, Settings> = self.settings.borrow();
            (settings.koi.swimming, settings.koi.speed_factor())
        };
        let unit: f32 = window.get_koi_field_unit().max(f32::EPSILON);
        let route: Route = Route {
            swimming,
            pointer: self
                .ripples
                .pointer()
                .filter(|_: &(f32, f32)| !self.away)
                .map(|(x, y): (f32, f32)| ((x - window.get_koi_field_x()) / unit, y / unit)),
        };
        match grab {
            Grab::Clicked(place) => self.swimmer.flee(place),
            Grab::Thrown(velocity) => self.swimmer.throw(velocity),
            Grab::Free | Grab::Held(..) => {}
        }
        self.ripple(window, step, time);
        self.rise(window, step, now);
        let before: Vec<(f32, f32)> = self.swimmer.joints.clone();
        if let Grab::Held(place, joint) = grab {
            self.swimmer.carry(step, joint, place, field);
        } else if self.swimmer.limp {
            self.swimmer.tumble(step);
        } else if let Some(velocity) = self.swimmer.flight {
            self.swimmer.glide(step, velocity);
        } else {
            self.swimmer
                .swim(step, time, self.pace * speed, field, route);
        }
        self.contain(field, now, step, &before, matches!(grab, Grab::Held(..)))
    }

    /// Keeps the whole koi inside the field, as it is about to be drawn. Tells whether it
    /// bounced off an edge.
    fn contain(
        &mut self,
        field: (f32, f32),
        now: Instant,
        step: f32,
        before: &[(f32, f32)],
        held: bool,
    ) -> bool {
        if field.0 <= 0.0 || field.1 <= 0.0 {
            return false;
        }
        let build: Build = Build::of(&self.settings.borrow().koi);
        let (puff, shake): (f32, f32) = self.swell((now - self.mood_since).as_secs_f32());
        let push: (f32, f32) = self.swimmer.keep_inside(build, puff, shake, field);
        if self.swimmer.limp {
            return self.swimmer.keep_momentum(step, before, push, held);
        }
        if self.swimmer.flight.is_some() {
            return self.swimmer.rebound(push);
        }
        if push != (0.0, 0.0) {
            self.swimmer.veer(step, field);
        }
        false
    }

    /// Moves the koi towards the layer it belongs to, rising slowly and diving fast, with a
    /// splash when it starts to come up on its own.
    fn rise(&mut self, window: &AppWindow, step: f32, now: Instant) {
        let layer: Layer = self.settings.borrow().koi.layer;
        let emerging: bool = self
            .emerging
            .is_some_and(|since: Instant| now - since < EMERGING);
        let above: bool = emerging
            || match layer {
                Layer::Below => false,
                Layer::Above => true,
                Layer::Surfacing => self.idle_for(now) >= SURFACING_IDLE,
            };
        if above && self.surface == 0.0 && layer == Layer::Surfacing && !self.away {
            self.splash(window);
        }
        self.surface = if above {
            (self.surface + step / RISE_SECONDS).min(1.0)
        } else {
            (self.surface - step / DIVE_SECONDS).max(0.0)
        };
    }

    /// How long Koi has been at rest without the mouse or the keyboard being used.
    fn idle_for(&self, now: Instant) -> Duration {
        if self.mood != Mood::Resting {
            return Duration::ZERO;
        }
        let since: Instant = self
            .ripples
            .last_input()
            .map_or(self.mood_since, |input: Instant| input.max(self.mood_since));
        now.saturating_duration_since(since)
    }

    /// Says what goes with a new mood.
    fn react(&mut self) {
        let english: &str = match self.mood {
            Mood::Thinking => "Hmm…",
            Mood::Asking => "Your turn",
            Mood::Failing => "Oops…",
            Mood::Reminding => "Hey!",
            Mood::Listening => "I'm listening",
            Mood::Resting | Mood::Speaking => {
                self.bubble = None;
                return;
            }
        };
        let words: &str = self.translated(english);
        self.say(words.to_string());
    }

    /// Ages the bubble and, while resting, says something now and then.
    fn chatter(&mut self, step: f32) {
        if let Some(bubble) = &mut self.bubble {
            bubble.age += step;
            if bubble.age > BUBBLE_SECONDS {
                self.bubble = None;
            }
        }
        if self.mood != Mood::Resting {
            return;
        }
        self.silence -= step;
        if self.silence > 0.0 {
            return;
        }
        self.silence = self.chance.between(CHATTER.0, CHATTER.1);
        let chosen: String = self.settings.borrow().koi.phrases.clone();
        let mut phrases: Vec<&str> = chosen
            .split('|')
            .map(str::trim)
            .filter(|phrase: &&str| !phrase.is_empty())
            .collect();
        if phrases.is_empty() {
            phrases = self.translated(IDLE_PHRASES).split('|').collect();
        }
        let index: usize = self.chance.between(0.0, phrases.len() as f32) as usize;
        if let Some(phrase) = phrases.get(index) {
            self.say(phrase.to_string());
        }
    }

    /// Shows the words over the koi, unless the user wants no bubbles.
    fn say(&mut self, words: String) {
        self.bubble = self
            .settings
            .borrow()
            .koi
            .bubbles
            .then_some(Bubble { words, age: 0.0 });
    }

    /// The words of the koi in the language of the interface.
    fn translated(&self, english: &'static str) -> &'static str {
        translate(&self.settings.borrow().language, "Koi", english)
    }

    /// Whether this frame can be skipped: the window is out of sight, or the koi rests
    /// in a window without the focus and was drawn a moment ago.
    fn can_wait(&self, window: &AppWindow, now: Instant) -> bool {
        let (minimized, focused): (bool, bool) = window
            .window()
            .with_winit_window(|native: &WinitWindow| {
                let unseen: bool =
                    native.is_minimized() == Some(true) || native.is_visible() == Some(false);
                (unseen, native.has_focus())
            })
            .unwrap_or((true, false));
        let background: bool = !focused && self.mood == Mood::Resting;
        minimized || (background && now - self.previous < BACKGROUND_FRAME)
    }

    /// Ages the waves of the voice and sends out new ones while it sounds.
    fn ripple(&mut self, window: &AppWindow, step: f32, time: f32) {
        for wave in &mut self.waves {
            wave.age += step;
        }
        self.waves.retain(|wave: &Wave| wave.age < WAVE_SECONDS);
        self.next_wave -= step;
        let talking: bool = self.speaker.is_playing() || is_replying(window);
        if talking && self.next_wave <= 0.0 && syllables(time) > 0.2 {
            self.next_wave = WAVE_PAUSE;
            self.waves.push(Wave { age: 0.0 });
        }
    }

    /// Disturbs the water behind the koi while it swims fast.
    fn leave_wake(&self, window: &AppWindow) {
        let speed: f32 = self.settings.borrow().koi.speed_factor();
        if self.swimmer.speed < WAKE_SPEED * speed.max(1.0) {
            return;
        }
        let (x, y): (f32, f32) = self.swimmer.spine(WAKE_ALONG);
        let unit: f32 = window.get_koi_field_unit();
        let point: (f32, f32) = (window.get_koi_field_x() + x * unit, y * unit);
        self.ripples.wake(window, point);
    }

    /// Splashes the water at the head of the koi.
    fn splash(&self, window: &AppWindow) {
        let (x, y): (f32, f32) = self.swimmer.joints[0];
        let unit: f32 = window.get_koi_field_unit();
        let point: (f32, f32) = (window.get_koi_field_x() + x * unit, y * unit);
        self.ripples.splash(window, point);
    }

    /// Tells the hand where the body of the koi is in the window.
    fn keep_body(&self, window: &AppWindow) {
        let build: Build = Build::of(&self.settings.borrow().koi);
        let unit: f32 = window.get_koi_field_unit();
        let left: f32 = window.get_koi_field_x();
        let body: Vec<Part> = self
            .swimmer
            .parts(build)
            .map(|((x, y), reach): Part| ((left + x * unit, y * unit), reach * unit))
            .collect();
        self.grip.set_body(body);
    }

    /// How much wider the koi is drawn and how far it shakes `age` seconds into the current
    /// mood.
    fn swell(&self, age: f32) -> (f32, f32) {
        let beating: bool = matches!(self.mood, Mood::Asking | Mood::Reminding) && age % 2.8 < 1.4;
        let beat: f32 = if beating {
            (age % 0.7 / 0.7 * PI).sin().powi(2)
        } else {
            0.0
        };
        let shake: f32 = if self.mood == Mood::Failing && age < SHAKE_SECONDS {
            (age * 40.0).sin() * 9.0 * (1.0 - age / SHAKE_SECONDS)
        } else {
            0.0
        };
        let breach: f32 = (self.surface * PI).sin() * BREACH_SWELL;
        let puff: f32 = 1.0 + beat * 0.12 + self.loudness * 0.15 + breach;
        (puff, shake)
    }

    /// The outline, the waves and the colors `age` seconds into the current mood.
    fn pose(&mut self, age: f32) -> Pose {
        let (puff, shake): (f32, f32) = self.swell(age);
        let spine: Vec<(f32, f32)> = (0..=WAVE_JOINTS)
            .map(|joint: usize| self.swimmer.spine(joint as f32 / WAVE_JOINTS as f32))
            .collect();
        let waves: Option<Vec<KoiWave>> = (self.waves_shown || !self.waves.is_empty()).then(|| {
            self.waves
                .iter()
                .map(|wave: &Wave| wave.shape(&spine))
                .collect()
        });
        self.waves_shown = !self.waves.is_empty();
        let look: Ref<'_, Settings> = self.settings.borrow();
        let koi: &Look = &look.koi;
        let build: Build = Build::of(koi);
        Pose {
            shape: self.swimmer.shape(build, puff, shake),
            waves,
            tone: self.mood.tone(),
        }
    }

    /// Decides the mood from what the window shows and whether the voice sounds.
    fn observe(&mut self, window: &AppWindow, now: Instant) -> Mood {
        let entries: ModelRc<ChatEntry> = window.get_entries();
        let count: usize = entries.row_count();
        if count != self.entries && last_kind(window) == Some(EntryKind::Reminder) {
            self.reminded = Some(now);
        }
        self.entries = count;

        let asking: bool = !window.get_confirmation_action().is_empty()
            || window.get_question_options().row_count() > 0;
        match window.get_live() {
            LiveState::Off => {}
            _ if !window.get_live_error().is_empty() => return Mood::Failing,
            LiveState::Listening => return Mood::Listening,
            _ if asking => return Mood::Asking,
            LiveState::Thinking => return Mood::Thinking,
            LiveState::Speaking => return Mood::Speaking,
        }

        let voice: VoiceMode = window.get_voice_mode();
        if asking {
            Mood::Asking
        } else if voice == VoiceMode::Dictation {
            Mood::Listening
        } else if self.speaker.is_playing() || is_replying(window) {
            Mood::Speaking
        } else if window.get_busy() || voice == VoiceMode::Transcribing {
            Mood::Thinking
        } else if !window.get_error_text().is_empty() {
            Mood::Failing
        } else if self
            .reminded
            .is_some_and(|since: Instant| now - since < REMINDER_TIME)
        {
            Mood::Reminding
        } else {
            Mood::Resting
        }
    }
}

/// What the hand did, moved from the coordinates of the window to those of the water.
fn in_water(window: &AppWindow, grab: Grab) -> Grab {
    let unit: f32 = window.get_koi_field_unit().max(f32::EPSILON);
    let left: f32 = window.get_koi_field_x();
    let place = |(x, y): (f32, f32)| -> (f32, f32) { ((x - left) / unit, y / unit) };
    match grab {
        Grab::Free => Grab::Free,
        Grab::Held(point, joint) => Grab::Held(place(point), joint),
        Grab::Clicked(point) => Grab::Clicked(place(point)),
        Grab::Thrown((x, y)) => Grab::Thrown((x / unit, y / unit)),
    }
}

/// Where the water of the main window lies from the corner of the window over the screen,
/// in logical pixels, unless the main window is out of sight.
fn app_on_screen(window: &AppWindow, screen: &KoiWindow) -> Option<(f32, f32)> {
    let corner = |native: &WinitWindow| -> Option<PhysicalPosition<i32>> {
        let shown: bool = native.is_visible() != Some(false) && native.is_minimized() != Some(true);
        shown.then(|| native.inner_position().ok()).flatten()
    };
    let app: PhysicalPosition<i32> = window.window().with_winit_window(corner).flatten()?;
    let desk: PhysicalPosition<i32> = screen.window().with_winit_window(corner).flatten()?;
    let scale: f32 = screen.window().scale_factor();
    Some((
        (app.x - desk.x) as f32 / scale + window.get_koi_field_x(),
        (app.y - desk.y) as f32 / scale,
    ))
}

/// How far to move something that spans from `low` to `high` so that it fits in a side of
/// the field, or centers it there if it is longer than the side.
fn push_inside(low: f32, high: f32, side: f32) -> f32 {
    if high - low > side - 2.0 * INSET {
        (side - low - high) / 2.0
    } else {
        (INSET - low).max(0.0) + (side - INSET - high).min(0.0)
    }
}

/// A velocity no faster than the koi can be thrown.
fn capped(velocity: (f32, f32)) -> (f32, f32) {
    let speed: f32 = velocity.0.hypot(velocity.1);
    let share: f32 = (FASTEST_THROW / speed.max(f32::EPSILON)).min(1.0);
    (velocity.0 * share, velocity.1 * share)
}

/// The mean of some velocities.
fn average(velocities: &[(f32, f32)]) -> (f32, f32) {
    let count: f32 = velocities.len().max(1) as f32;
    let (x, y): (f32, f32) = velocities
        .iter()
        .fold((0.0, 0.0), |sum: (f32, f32), velocity: &(f32, f32)| {
            (sum.0 + velocity.0, sum.1 + velocity.1)
        });
    (x / count, y / count)
}

/// Kind of the newest entry of the conversation.
fn last_kind(window: &AppWindow) -> Option<EntryKind> {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    entries
        .row_count()
        .checked_sub(1)
        .and_then(|row: usize| entries.row_data(row))
        .map(|entry: ChatEntry| entry.kind)
}

/// Whether the text of a reply is arriving.
fn is_replying(window: &AppWindow) -> bool {
    window.get_busy() && last_kind(window) == Some(EntryKind::Assistant)
}

/// Eases a progress from 0 to 1 at both of its ends.
fn smooth(progress: f32) -> f32 {
    progress * progress * (3.0 - 2.0 * progress)
}

/// Rise and fall of a voice talking, between 0 and 1.
fn syllables(time: f32) -> f32 {
    ((time * 5.0).sin() * 0.55 + (time * 9.3).sin() * 0.35 + 0.15).max(0.0)
}

/// The same angle between minus half a turn and half a turn.
fn wrap(angle: f32) -> f32 {
    angle.sin().atan2(angle.cos())
}

/// Straight distance between two points.
fn distance(from: (f32, f32), to: (f32, f32)) -> f32 {
    (to.0 - from.0).hypot(to.1 - from.1)
}

/// Appends one closed part to a path.
///
/// Slint cuts out a part wound the wrong way, judging it without its closing edge, so
/// every part is wound the same way and returns to its first point.
fn add(commands: &mut String, mut points: Vec<(f32, f32)>) {
    if signed_area(&points) > 0.0 {
        points.reverse();
    }
    points.extend(points.first().copied());
    add_line(commands, &points);
    commands.push_str("Z ");
}

/// Appends one open line to a path.
fn add_line(commands: &mut String, points: &[(f32, f32)]) {
    for (index, (x, y)) in points.iter().enumerate() {
        let command: char = if index == 0 { 'M' } else { 'L' };
        let _ = write!(commands, "{command} {x:.2} {y:.2} ");
    }
}

/// Wide see-through fan of the tail, as distances past the end of the spine and aside of
/// it.
fn tail_veil_points() -> Vec<(f32, f32)> {
    let upper: (f32, f32) = (44.0, 20.0);
    let lower: (f32, f32) = (44.0, -20.0);
    curves(&[
        [(-8.0, 3.0), (8.0, 3.0), (16.0, 22.0), upper],
        [upper, (34.0, 14.0), (26.0, 5.0), (24.0, 0.0)],
        [(24.0, 0.0), (26.0, -5.0), (34.0, -14.0), lower],
        [lower, (16.0, -22.0), (8.0, -3.0), (-8.0, -3.0)],
    ])
}

/// Solid streak along one lobe of the tail, on the side given by `side`.
fn tail_lobe_points(side: f32) -> Vec<(f32, f32)> {
    curves(&[[
        (-6.0, 0.0),
        (10.0, side * 2.0),
        (18.0, side * 8.0),
        (36.0, side * 15.0),
    ]])
}

/// Half width of the body at `along` the spine: a round nose that thins towards the tail.
fn half_width(along: f32, body: f32) -> f32 {
    if along < NOSE {
        body * (1.0 - ((NOSE - along) / NOSE).powi(2)).max(0.0).sqrt()
    } else {
        let rest: f32 = ((1.0 - along) / (1.0 - NOSE)).max(0.0);
        PEDUNCLE + (body - PEDUNCLE) * rest.powf(1.35)
    }
}

/// Both flanks of the body, with more points near the nose.
fn body_points(body: f32) -> Vec<(f32, f32)> {
    let flank = |segment: usize, side: f32| {
        let along: f32 = (segment as f32 / SEGMENTS as f32).powf(1.6);
        (along, side * half_width(along, body))
    };
    (0..=SEGMENTS)
        .map(|segment: usize| flank(segment, 1.0))
        .chain(
            (0..=SEGMENTS)
                .rev()
                .map(|segment: usize| flank(segment, -1.0)),
        )
        .collect()
}

/// Point of a front fin `past` the flank, at a place of the spine that trails further
/// back the longer the fin is.
fn front_fin_point(side: f32, build: Build, along: f32, past: f32) -> (f32, f32) {
    let trail: f32 = 0.21 + (along - 0.21) * (1.0 + (build.fin - 1.0) * 0.5);
    (trail, side * (build.body + past * build.fin))
}

/// Fan of one of the fins behind the head, on one side when `side` is 1 and on the other
/// when it is -1. `flap` moves its tip.
fn front_fin_points(side: f32, flap: f32, build: Build) -> Vec<(f32, f32)> {
    let body: f32 = build.body;
    let point = |along: f32, past: f32| front_fin_point(side, build, along, past);
    let tip: (f32, f32) = point(0.38, 19.0 + flap);
    curves(&[
        [
            (0.19, side * body * 0.6),
            point(0.2, 9.0),
            point(0.29, 23.0 + flap),
            tip,
        ],
        [
            tip,
            point(0.45, 14.0),
            (0.36, side * body * 0.8),
            (0.29, side * body * 0.5),
        ],
    ])
}

/// Point of a middle fin `past` the flank where it starts, trailing further back the
/// longer the fin is.
fn middle_fin_point(side: f32, build: Build, along: f32, past: f32) -> (f32, f32) {
    let root: f32 = half_width(0.55, build.body);
    let trail: f32 = 0.55 + (along - 0.55) * (1.0 + (build.fin - 1.0) * 0.5);
    (trail, side * (root + past * build.fin))
}

/// Small fin halfway down one side of the body.
fn middle_fin_points(side: f32, flap: f32, build: Build) -> Vec<(f32, f32)> {
    let root: f32 = side * half_width(0.55, build.body);
    let point = |along: f32, past: f32| middle_fin_point(side, build, along, past);
    let tip: (f32, f32) = point(0.66, 11.0 - flap * 0.6);
    curves(&[
        [(0.51, root * 0.7), point(0.52, 5.0), point(0.59, 13.0), tip],
        [
            tip,
            point(0.66, 4.0),
            (0.62, root * 0.7),
            (0.58, root * 0.4),
        ],
    ])
}

/// Curves of the rays of the fins on one side of the body.
fn fin_rays(side: f32, build: Build) -> [[(f32, f32); 4]; 3] {
    let body: f32 = side * build.body;
    let root: f32 = side * half_width(0.55, build.body);
    let front = |along: f32, past: f32| front_fin_point(side, build, along, past);
    let middle = |along: f32, past: f32| middle_fin_point(side, build, along, past);
    [
        [
            (0.22, body * 0.8),
            front(0.25, 6.0),
            front(0.29, 12.0),
            front(0.33, 19.0),
        ],
        [
            (0.24, body * 0.8),
            front(0.28, 3.0),
            front(0.33, 9.0),
            front(0.39, 15.0),
        ],
        [
            (0.53, root * 0.8),
            middle(0.56, 3.0),
            middle(0.6, 7.0),
            middle(0.64, 10.0),
        ],
    ]
}

/// Points of some cubic Bezier curves, one after the other.
fn curves(segments: &[[(f32, f32); 4]]) -> Vec<(f32, f32)> {
    segments
        .iter()
        .flat_map(|[start, first, second, end]: &[(f32, f32); 4]| {
            (0..=CURVE_STEPS).map(|step: usize| {
                let done: f32 = step as f32 / CURVE_STEPS as f32;
                let left: f32 = 1.0 - done;
                let weights: [f32; 4] = [
                    left.powi(3),
                    3.0 * left.powi(2) * done,
                    3.0 * left * done.powi(2),
                    done.powi(3),
                ];
                (
                    weights[0] * start.0
                        + weights[1] * first.0
                        + weights[2] * second.0
                        + weights[3] * end.0,
                    weights[0] * start.1
                        + weights[1] * first.1
                        + weights[2] * second.1
                        + weights[3] * end.1,
                )
            })
        })
        .collect()
}

/// Area of a polygon, positive or negative after the direction in which it is wound.
fn signed_area(points: &[(f32, f32)]) -> f32 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|((x, y), (next_x, next_y))| x * next_y - next_x * y)
        .sum::<f32>()
        / 2.0
}

/// How loud the voice heard or spoken is right now, between 0 and 1.
fn loudness_of(window: &AppWindow, mood: Mood, time: f32) -> f32 {
    match mood {
        Mood::Listening => {
            let levels: ModelRc<f32> = window.get_levels();
            levels
                .row_count()
                .checked_sub(1)
                .and_then(|row: usize| levels.row_data(row))
                .unwrap_or(0.0)
        }
        Mood::Speaking => ((time * 5.0).sin() * 0.55 + (time * 9.3).sin() * 0.35).max(0.0),
        _ => 0.0,
    }
}

/// Animates the koi for as long as the returned timer is kept.
pub fn animate(
    window: &AppWindow,
    screen: Weak<KoiWindow>,
    speaker: Speaker,
    ripples: Ripples,
    grip: Grip,
    settings: Rc<RefCell<Settings>>,
) -> Timer {
    let handle: Weak<AppWindow> = window.as_weak();
    let mut animation: Animation = Animation::new(speaker, ripples, grip, settings);
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, FRAME, move || {
        if let (Some(window), Some(screen)) = (handle.upgrade(), screen.upgrade()) {
            animation.draw(&window, &screen);
        }
    });
    timer
}
