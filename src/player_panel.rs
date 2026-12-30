//! Shows what is playing on Windows in the player of the window and passes its buttons on.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use koi::media::{self, Picture};
use koi::player::{Control, Player, Track};
use slint::{ComponentHandle, Weak};

use crate::{AppWindow, NowPlaying, Playback, screen};

/// Pause between two readings of what is playing.
const READ_INTERVAL: Duration = Duration::from_secs(1);

/// Pause between two readings while the player has not yet done what was asked.
const SETTLE_INTERVAL: Duration = Duration::from_millis(100);

/// Longest wait for the player to do what was asked before showing what it reports.
const SETTLE_LIMIT: Duration = Duration::from_secs(3);

/// Farthest from the place asked for that a track counts as moved there, as a fraction.
const SEEK_TOLERANCE: f32 = 0.05;

/// Longest side of the cover shown, in pixels.
const COVER_SIDE: u32 = 480;

/// What was last read of the player.
#[derive(Default)]
struct Reading {
    title: String,
    playing: bool,
    position: Duration,
}

/// What a request should change in what the player reports.
enum Change {
    Playing(bool),
    Position(f32),
    Track { title: String, position: Duration },
}

impl Change {
    /// The change that a request asks for, after those still awaited.
    fn asked(request: Control, last: &Reading, awaited: Option<&Change>) -> Self {
        match request {
            Control::Toggle => Self::Playing(match awaited {
                Some(Self::Playing(playing)) => !playing,
                _ => !last.playing,
            }),
            Control::Seek(fraction) => Self::Position(fraction),
            Control::Previous | Control::Next => Self::Track {
                title: last.title.clone(),
                position: last.position,
            },
        }
    }

    /// Whether the player already reports this change. Going back may restart the same
    /// track.
    fn shows_in(&self, track: &Track) -> bool {
        match self {
            Self::Playing(playing) => track.playing == *playing,
            Self::Position(fraction) => {
                let reached: f32 = track.position.as_secs_f32() / track.duration.as_secs_f32();
                (reached - fraction).abs() <= SEEK_TOLERANCE
            }
            Self::Track { title, position } => track.title != *title || track.position < *position,
        }
    }
}

/// Follows the player of Windows on a thread of its own, as its calls block, and sends it
/// what the user presses.
pub fn connect(window: &AppWindow) {
    let (sender, receiver): (Sender<Control>, Receiver<Control>) = mpsc::channel();
    let handle: Weak<AppWindow> = window.as_weak();
    thread::spawn(move || follow(&handle, &receiver));

    let playback: Playback<'_> = window.global::<Playback>();
    let toggle: Sender<Control> = sender.clone();
    let toggled: Weak<AppWindow> = window.as_weak();
    playback.on_toggle(move || {
        show_asked(&toggled, |track: &mut NowPlaying| {
            track.playing = !track.playing
        });
        let _ = toggle.send(Control::Toggle);
    });
    let previous: Sender<Control> = sender.clone();
    playback.on_previous(move || {
        let _ = previous.send(Control::Previous);
    });
    let next: Sender<Control> = sender.clone();
    playback.on_next(move || {
        let _ = next.send(Control::Next);
    });
    let sought: Weak<AppWindow> = window.as_weak();
    playback.on_seek(move |fraction: f32| {
        show_asked(&sought, |track: &mut NowPlaying| track.progress = fraction);
        let _ = sender.send(Control::Seek(fraction));
    });
}

/// Shows what was asked of the player at once, ahead of its answer.
fn show_asked(window: &Weak<AppWindow>, change: impl FnOnce(&mut NowPlaying)) {
    if let Some(window) = window.upgrade() {
        let playback: Playback<'_> = window.global::<Playback>();
        let mut track: NowPlaying = playback.get_track();
        change(&mut track);
        playback.set_track(track);
    }
}

/// Reads the player until the window closes, applying each request as soon as it arrives.
/// After one, it reads often and shows nothing until the player reports the change, so the
/// earlier state does not come back for a moment.
fn follow(window: &Weak<AppWindow>, requests: &Receiver<Control>) {
    let player: Player = match Player::open() {
        Ok(player) => player,
        Err(error) => {
            let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
                window.set_error_text(format!("Could not follow the player: {error}").into());
            });
            return;
        }
    };
    let mut shown_cover: Vec<u8> = Vec::new();
    let mut last: Reading = Reading::default();
    let mut awaited: Option<(Change, Instant)> = None;
    loop {
        let track: Option<Track> = player.track();
        let settled: bool = awaited
            .as_ref()
            .is_none_or(|(change, limit): &(Change, Instant)| {
                Instant::now() >= *limit
                    || track
                        .as_ref()
                        .is_none_or(|track: &Track| change.shows_in(track))
            });
        if settled {
            awaited = None;
            last = track
                .as_ref()
                .map_or_else(Reading::default, |track: &Track| Reading {
                    title: track.title.clone(),
                    playing: track.playing,
                    position: track.position,
                });
            if !publish(window, track, &mut shown_cover) {
                return;
            }
        }
        let pause: Duration = if awaited.is_some() {
            SETTLE_INTERVAL
        } else {
            READ_INTERVAL
        };
        match requests.recv_timeout(pause) {
            Ok(request) => {
                let earlier: Option<&Change> = awaited
                    .as_ref()
                    .map(|(change, _): &(Change, Instant)| change);
                let change: Change = Change::asked(request, &last, earlier);
                let _ = player.control(request);
                awaited = Some((change, Instant::now() + SETTLE_LIMIT));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Sends a reading to the window, decoding the cover if it changed, and tells whether the
/// window is still there.
fn publish(window: &Weak<AppWindow>, mut track: Option<Track>, shown_cover: &mut Vec<u8>) -> bool {
    let bytes: Vec<u8> = track
        .as_mut()
        .map(|track: &mut Track| std::mem::take(&mut track.cover))
        .unwrap_or_default();
    let new_cover: Option<Option<Picture>> = (bytes != *shown_cover).then(|| {
        *shown_cover = bytes;
        media::decode(shown_cover, COVER_SIDE).ok()
    });
    window
        .upgrade_in_event_loop(move |window: AppWindow| show(&window, track, new_cover))
        .is_ok()
}

/// Gives the window the track, keeping the cover unless it changed. A closed player comes
/// back with the next track.
fn show(window: &AppWindow, track: Option<Track>, new_cover: Option<Option<Picture>>) {
    let playback: Playback<'_> = window.global::<Playback>();
    let previous: NowPlaying = playback.get_track();
    let cover: slint::Image = match new_cover {
        Some(picture) => picture.as_ref().map(screen::image).unwrap_or_default(),
        None => previous.cover,
    };
    let shown: NowPlaying = track.map_or_else(NowPlaying::default, |track: Track| NowPlaying {
        source: track.source.into(),
        title: track.title.into(),
        artist: track.artist.into(),
        album: track.album.into(),
        cover,
        playing: track.playing,
        progress: if track.duration.is_zero() {
            0.0
        } else {
            track.position.as_secs_f32() / track.duration.as_secs_f32()
        },
        position: clock(track.position).into(),
        length: if track.duration.is_zero() {
            Default::default()
        } else {
            clock(track.duration).into()
        },
        can_previous: track.can_previous,
        can_next: track.can_next,
        can_seek: track.can_seek,
    });
    if shown.title != previous.title {
        playback.set_dismissed(false);
    }
    playback.set_track(shown);
}

/// A time as players write it: `3:05`, or `1:02:09` past an hour.
fn clock(time: Duration) -> String {
    let seconds: u64 = time.as_secs();
    let (hours, minutes, seconds): (u64, u64, u64) =
        (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
