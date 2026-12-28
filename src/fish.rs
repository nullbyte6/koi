//! Animation of the koi: reads what the window is doing and draws it to match.

use std::f32::consts::PI;
use std::fmt::Write;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, Weak};

use crate::{AppWindow, ChatEntry, EntryKind, KoiTone, VoiceMode};

/// Pause between two frames of the animation.
const FRAME: Duration = Duration::from_millis(33);

/// How long a new reminder is announced.
const REMINDER_TIME: Duration = Duration::from_secs(4);

/// Radius of the circle that the figure breathes around.
const CIRCLE: f32 = 67.0;

/// Radius of the circle that the spine of the koi follows.
const SPINE: f32 = 46.0;

/// Half width of the body behind the head.
const BODY: f32 = 20.0;

/// Half width of the body where the tail fin starts.
const PEDUNCLE: f32 = 2.2;

/// Share of the spine that rounds the nose.
const NOSE: f32 = 0.17;

/// Points used to draw each side of the body.
const SEGMENTS: usize = 70;

/// Points used to draw each curve of a fin.
const CURVE_STEPS: usize = 20;

/// Seconds that the figure shakes when something fails.
const SHAKE_SECONDS: f32 = 0.7;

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
    sweep_degrees: f32,
    wave: f32,
}

impl Mood {
    /// Pose that the figure drifts towards in this mood.
    fn pose(self) -> Pose {
        let (speed, sweep_degrees, wave): (f32, f32, f32) = match self {
            Mood::Resting => (0.25, 248.0, 0.032),
            Mood::Listening => (0.15, 236.0, 0.020),
            Mood::Thinking => (2.4, 215.0, 0.015),
            Mood::Speaking => (0.6, 248.0, 0.050),
            Mood::Asking => (0.08, 248.0, 0.020),
            Mood::Failing => (0.0, 190.0, 0.0),
            Mood::Reminding => (0.4, 256.0, 0.045),
        };
        Pose {
            speed,
            sweep_degrees,
            wave,
        }
    }

    /// Colors that the figure wears in this mood.
    fn tone(self) -> KoiTone {
        match self {
            Mood::Asking => KoiTone::Asking,
            Mood::Failing => KoiTone::Failing,
            _ => KoiTone::Normal,
        }
    }
}

impl Pose {
    /// Moves this pose a fraction of the way towards `target`.
    fn approach(&mut self, target: Pose, fraction: f32) {
        let blend = |from: &mut f32, to: f32| *from += (to - *from) * fraction;
        blend(&mut self.speed, target.speed);
        blend(&mut self.sweep_degrees, target.sweep_degrees);
        blend(&mut self.wave, target.wave);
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

/// Where the spine of the koi lies in the current frame.
struct Spine {
    head: f32,
    sweep: f32,
    shake: f32,
    scale: f32,
    ripple: f32,
    wag: f32,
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
            angle: -0.75,
            ripple: 0.0,
            loudness: 0.0,
            entries: 0,
            reminded: None,
        }
    }

    /// Advances to the present and hands the new outline to the window.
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

        let spine: Spine = self.spine(time, (now - self.mood_since).as_secs_f32());
        window.set_koi_outline(spine.outline().into());
        window.set_koi_tone(mood.tone());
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

    /// Spine of the koi, `age` seconds into the current mood.
    fn spine(&self, time: f32, age: f32) -> Spine {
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
        let bounds: f32 = CIRCLE + (time * 1.2).sin() * 1.2 + beat * 5.0 + self.loudness * 7.0;
        Spine {
            head: self.angle,
            sweep: self.pose.sweep_degrees.to_radians(),
            shake,
            scale: bounds / CIRCLE,
            ripple: self.ripple,
            wag: self.pose.wave * SPINE * 1.5,
        }
    }
}

impl Spine {
    /// Point at `along` the spine, from 0 at the nose to 1 at the tail, moved `aside`
    /// away from the center of the figure. The body waves more towards the tail.
    fn at(&self, along: f32, aside: f32) -> (f32, f32) {
        let angle: f32 = self.head - self.sweep * along;
        let wave: f32 = (self.ripple - along * 3.2).sin() * self.wag * along * along;
        let radius: f32 = (SPINE + aside + wave) * self.scale;
        (self.shake + angle.cos() * radius, angle.sin() * radius)
    }

    /// Closed path of the body and every fin.
    fn outline(&self) -> String {
        let mut commands: String = String::new();
        self.add(&mut commands, body_points());
        for side in [1.0, -1.0] {
            self.add(&mut commands, side_fin_points(side));
        }
        self.add(&mut commands, self.tail_points());
        commands
    }

    /// Appends one closed part, given along and aside the spine.
    ///
    /// Slint cuts out a part wound the wrong way, judging it without its closing edge, so
    /// every part is wound the same way and returns to its first point.
    fn add(&self, commands: &mut String, part: Vec<(f32, f32)>) {
        let mut points: Vec<(f32, f32)> = part
            .into_iter()
            .map(|(along, aside): (f32, f32)| self.at(along, aside))
            .collect();
        if signed_area(&points) > 0.0 {
            points.reverse();
        }
        points.extend(points.first().copied());
        for (index, (x, y)) in points.iter().enumerate() {
            let command: char = if index == 0 { 'M' } else { 'L' };
            let _ = write!(commands, "{command} {x:.2} {y:.2} ");
        }
        commands.push_str("Z ");
    }

    /// Forked fin at the end of the spine, along and aside of it.
    fn tail_points(&self) -> Vec<(f32, f32)> {
        let length: f32 = self.sweep * SPINE;
        let root: f32 = half_width(1.0 - 6.0 / length);
        let flick: f32 = (self.ripple - 4.0).sin() * self.wag * 0.6;
        let upper: (f32, f32) = (34.0, 19.0 + flick);
        let lower: (f32, f32) = (34.0, -19.0 + flick);
        curves(&[
            [(-6.0, root), (6.0, 2.0), (12.0, 17.0), upper],
            [upper, (27.0, 8.0), (23.0, 3.0), (17.0, 0.0)],
            [(17.0, 0.0), (23.0, -3.0), (27.0, -8.0), lower],
            [lower, (12.0, -17.0), (6.0, -2.0), (-6.0, -root)],
        ])
        .into_iter()
        .map(|(past, aside): (f32, f32)| (1.0 + past / length, aside))
        .collect()
    }
}

/// Half width of the body at `along` the spine: a round nose that thins towards the tail.
fn half_width(along: f32) -> f32 {
    if along < NOSE {
        BODY * (1.0 - ((NOSE - along) / NOSE).powi(2)).max(0.0).sqrt()
    } else {
        let rest: f32 = ((1.0 - along) / (1.0 - NOSE)).max(0.0);
        PEDUNCLE + (BODY - PEDUNCLE) * rest.powf(1.35)
    }
}

/// Both flanks of the body, with more points near the nose.
fn body_points() -> Vec<(f32, f32)> {
    let flank = |segment: usize, side: f32| {
        let along: f32 = (segment as f32 / SEGMENTS as f32).powf(1.6);
        (along, side * half_width(along))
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

/// One of the fins behind the head, on the outer side when `side` is 1 and on the inner
/// side when it is -1.
fn side_fin_points(side: f32) -> Vec<(f32, f32)> {
    let reach: f32 = BODY + if side > 0.0 { 12.0 } else { 10.0 };
    let tip: (f32, f32) = (0.45, side * reach);
    curves(&[
        [
            (0.19, side * BODY * 0.7),
            (0.23, side * (BODY + 7.0)),
            (0.33, side * (reach + 3.0)),
            tip,
        ],
        [
            tip,
            (0.41, side * BODY * 0.7),
            (0.36, side * BODY * 0.4),
            (0.31, side * BODY * 0.2),
        ],
    ])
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
