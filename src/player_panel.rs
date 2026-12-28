//! Shows what is playing on Windows in the player of the window and passes its buttons on.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use koi::media::{self, Picture};
use koi::player::{Control, Player, Track};
use slint::{ComponentHandle, Weak};

use crate::{AppWindow, NowPlaying, Playback, screen};

/// Pause between two readings of what is playing.
const READ_INTERVAL: Duration = Duration::from_secs(1);

/// Longest side of the cover shown, in pixels.
const COVER_SIDE: u32 = 480;

/// Follows the player of Windows on a thread of its own, as its calls block, and sends it
/// what the user presses.
pub fn connect(window: &AppWindow) {
    let (sender, receiver): (Sender<Control>, Receiver<Control>) = mpsc::channel();
    let handle: Weak<AppWindow> = window.as_weak();
    thread::spawn(move || follow(&handle, &receiver));

    let playback: Playback<'_> = window.global::<Playback>();
    let toggle: Sender<Control> = sender.clone();
    playback.on_toggle(move || {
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
    playback.on_seek(move |fraction: f32| {
        let _ = sender.send(Control::Seek(fraction));
    });
}

/// Reads the player until the window closes, applying each request as soon as it arrives.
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
    loop {
        let mut track: Option<Track> = player.track();
        let bytes: Vec<u8> = track
            .as_mut()
            .map(|track: &mut Track| std::mem::take(&mut track.cover))
            .unwrap_or_default();
        let new_cover: Option<Option<Picture>> = (bytes != shown_cover).then(|| {
            shown_cover = bytes;
            media::decode(&shown_cover, COVER_SIDE).ok()
        });
        let published: Result<(), slint::EventLoopError> =
            window.upgrade_in_event_loop(move |window: AppWindow| show(&window, track, new_cover));
        if published.is_err() {
            return;
        }
        match requests.recv_timeout(READ_INTERVAL) {
            Ok(request) => {
                let _ = player.control(request);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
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
