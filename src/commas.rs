//! Animation of the two commas: reads what the window is doing and draws them to match.

use std::f32::consts::{PI, TAU};
use std::fmt::Write;
use std::time::{Duration, Instant};

use slint::{Color, ComponentHandle, Model, ModelRc, Timer, TimerMode, Weak};

use crate::{AppWindow, ChatEntry, CommaShape, EntryKind, VoiceMode};

/// Pause between two frames of the animation.
const FRAME: Duration = Duration::from_millis(33);

/// How long a new reminder is announced.
const REMINDER_TIME: Duration = Duration::from_secs(4);

/// Distance from the center of the figure to the center of each head.
const RADIUS: f32 = 44.0;

/// Radius of each head.
const HEAD: f32 = 23.0;

/// Straight pieces used to draw each side of a tail.
const SEGMENTS: usize = 60;

/// Seconds that the figure shakes when something fails.
const SHAKE_SECONDS: f32 = 0.7;

const CORAL: [f32; 3] = [232.0, 100.0, 60.0];
const GRAY: [f32; 3] = [140.0, 140.0, 140.0];
const TEAL: [f32; 3] = [29.0, 158.0, 117.0];
const AMBER: [f32; 3] = [239.0, 159.0, 39.0];
const RED: [f32; 3] = [226.0, 75.0, 74.0];
const VIOLET: [f32; 3] = [127.0, 119.0, 221.0];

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

/// Shape and movement of the figure, either wanted by a mood or currently drawn.
#[derive(Clone, Copy)]
struct Pose {
    speed: f32,
    separation: f32,
    tail_degrees: f32,
    wave: f32,
    first: [f32; 3],
    second: [f32; 3],
}

impl Mood {
    /// Pose that the figure drifts towards in this mood.
    fn pose(self) -> Pose {
        let (speed, separation, tail_degrees, wave, first, second): (
            f32,
            f32,
            f32,
            f32,
            [f32; 3],
            [f32; 3],
        ) = match self {
            Mood::Resting => (0.25, -6.0, 131.0, 0.032, CORAL, GRAY),
            Mood::Listening => (0.15, 4.0, 125.0, 0.020, TEAL, TEAL),
            Mood::Thinking => (2.4, -8.0, 115.0, 0.015, CORAL, GRAY),
            Mood::Speaking => (0.6, -3.0, 131.0, 0.050, CORAL, CORAL),
            Mood::Asking => (0.08, 3.0, 131.0, 0.020, AMBER, AMBER),
            Mood::Failing => (0.0, 18.0, 105.0, 0.0, RED, RED),
            Mood::Reminding => (0.4, -4.0, 140.0, 0.045, VIOLET, VIOLET),
        };
        Pose {
            speed,
            separation,
            tail_degrees,
            wave,
            first,
            second,
        }
    }
}

impl Pose {
    /// Moves this pose a fraction of the way towards `target`.
    fn approach(&mut self, target: Pose, fraction: f32) {
        let blend = |from: &mut f32, to: f32| *from += (to - *from) * fraction;
        blend(&mut self.speed, target.speed);
        blend(&mut self.separation, target.separation);
        blend(&mut self.tail_degrees, target.tail_degrees);
        blend(&mut self.wave, target.wave);
        for channel in 0..3 {
            blend(&mut self.first[channel], target.first[channel]);
            blend(&mut self.second[channel], target.second[channel]);
        }
    }
}

/// Everything that changes from one frame to the next.
struct Animation {
    started: Instant,
    previous: Instant,
    mood: Mood,
    mood_since: Instant,
    pose: Pose,
    angle: f32,
    ripple: f32,
    loudness: f32,
    entries: usize,
    reminded: Option<Instant>,
}

/// Size and place of one comma in the current frame.
struct Placement {
    angle: f32,
    center: (f32, f32),
    radius: f32,
    head: f32,
    ripple: f32,
}

impl Animation {
    /// A figure at rest.
    fn new() -> Self {
        let now: Instant = Instant::now();
        Self {
            started: now,
            previous: now,
            mood: Mood::Resting,
            mood_since: now,
            pose: Mood::Resting.pose(),
            angle: -0.5,
            ripple: 0.0,
            loudness: 0.0,
            entries: 0,
            reminded: None,
        }
    }

    /// Advances to the present and hands the new shapes to the window.
    fn draw(&mut self, window: &AppWindow) {
        let now: Instant = Instant::now();
        let step: f32 = (now - self.previous).as_secs_f32().min(0.1);
        let time: f32 = (now - self.started).as_secs_f32();
        self.previous = now;

        let mood: Mood = self.observe(window, now);
        if mood != self.mood {
            self.mood = mood;
            self.mood_since = now;
        }
        self.pose.approach(mood.pose(), (step * 3.5).min(1.0));
        let heard: f32 = loudness_of(window, mood, time);
        self.loudness += (heard - self.loudness) * (step * 8.0).min(1.0);
        self.angle += self.pose.speed * (1.0 + 0.25 * (time * 1.1).sin()) * step;
        self.ripple += (1.4 + self.pose.speed * 1.6) * step;

        let [first, second]: [CommaShape; 2] =
            self.shapes(time, (now - self.mood_since).as_secs_f32());
        window.set_first_comma(first);
        window.set_second_comma(second);
    }

    /// Decides the mood from what the window shows.
    fn observe(&mut self, window: &AppWindow, now: Instant) -> Mood {
        let entries: ModelRc<ChatEntry> = window.get_entries();
        let count: usize = entries.row_count();
        let last: Option<EntryKind> = count
            .checked_sub(1)
            .and_then(|row: usize| entries.row_data(row))
            .map(|entry: ChatEntry| entry.kind);
        if count != self.entries && last == Some(EntryKind::Reminder) {
            self.reminded = Some(now);
        }
        self.entries = count;

        let voice: VoiceMode = window.get_voice_mode();
        if !window.get_confirmation_action().is_empty() {
            Mood::Asking
        } else if voice == VoiceMode::Note || voice == VoiceMode::Dictation {
            Mood::Listening
        } else if window.get_busy() && last == Some(EntryKind::Assistant) {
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

    /// Outlines of both commas, `age` seconds into the current mood.
    fn shapes(&self, time: f32, age: f32) -> [CommaShape; 2] {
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
        let radius: f32 = RADIUS + (time * 1.2).sin() * 1.2 + beat * 4.0 + self.loudness * 5.0;
        let head: f32 = HEAD + self.loudness * 3.0 + beat * 1.5;

        [(0.0, self.pose.first), (PI, self.pose.second)].map(|(turn, tint): (f32, [f32; 3])| {
            let angle: f32 = self.angle + turn;
            let placement: Placement = Placement {
                angle,
                center: (
                    shake + angle.cos() * self.pose.separation,
                    angle.sin() * self.pose.separation,
                ),
                radius,
                head,
                ripple: self.ripple + turn,
            };
            CommaShape {
                tail: self.tail(&placement).into(),
                head: circle(&placement).into(),
                tint: Color::from_rgb_u8(tint[0] as u8, tint[1] as u8, tint[2] as u8),
            }
        })
    }

    /// Outline of a tail, which leaves its head smoothly and waves more towards the tip.
    fn tail(&self, placement: &Placement) -> String {
        let length: f32 = self.pose.tail_degrees / 360.0 * TAU;
        let mut outer: Vec<(f32, f32)> = Vec::with_capacity(SEGMENTS + 1);
        let mut inner: Vec<(f32, f32)> = Vec::with_capacity(SEGMENTS + 1);
        for segment in 0..=SEGMENTS {
            let along: f32 = segment as f32 / SEGMENTS as f32;
            let angle: f32 = placement.angle - length * along;
            let half: f32 = placement.head * (1.0 - along.powf(1.7)).max(0.0).powf(1.45);
            let wave: f32 = (placement.ripple - along * 3.2).sin()
                * placement.radius
                * self.pose.wave
                * along
                * along
                * 2.2;
            let middle: f32 = placement.radius + (placement.head - half) * 0.45 + wave;
            let point = |distance: f32| {
                (
                    placement.center.0 + angle.cos() * distance,
                    placement.center.1 + angle.sin() * distance,
                )
            };
            outer.push(point(middle + half));
            inner.push(point(middle - half));
        }

        let mut commands: String = String::new();
        for (index, (x, y)) in outer.iter().chain(inner.iter().rev()).enumerate() {
            let command: char = if index == 0 { 'M' } else { 'L' };
            let _ = write!(commands, "{command} {x:.2} {y:.2} ");
        }
        commands.push('Z');
        commands
    }
}

/// Outline of the round head of a comma.
fn circle(placement: &Placement) -> String {
    let radius: f32 = placement.head;
    let x: f32 = placement.center.0 + placement.angle.cos() * placement.radius;
    let y: f32 = placement.center.1 + placement.angle.sin() * placement.radius;
    let left: f32 = x - radius;
    let right: f32 = x + radius;
    format!(
        "M {left:.2} {y:.2} A {radius:.2} {radius:.2} 0 1 0 {right:.2} {y:.2} \
         A {radius:.2} {radius:.2} 0 1 0 {left:.2} {y:.2} Z"
    )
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

/// Animates the commas for as long as the returned timer is kept.
pub fn animate(window: &AppWindow) -> Timer {
    let handle: Weak<AppWindow> = window.as_weak();
    let mut animation: Animation = Animation::new();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, FRAME, move || {
        if let Some(window) = handle.upgrade() {
            animation.draw(&window);
        }
    });
    timer
}
