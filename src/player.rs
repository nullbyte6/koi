//! What Windows says Spotify is playing, and the controls of its player.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamWithContentType};
use windows::core::Result;

/// Units of 100 nanoseconds, the ones of Windows, in a second.
const TICKS_PER_SECOND: i64 = 10_000_000;

/// Seconds between 1601, where the clock of Windows starts, and 1970.
const WINDOWS_EPOCH_SECONDS: i64 = 11_644_473_600;

/// Largest cover that is read, in bytes.
const COVER_LIMIT: u64 = 8 * 1024 * 1024;

/// Name of the only player that is followed.
const SPOTIFY: &str = "Spotify";

/// Song or video that a player has loaded.
pub struct Track {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position: Duration,
    pub duration: Duration,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_seek: bool,
    /// Encoded picture of the cover or thumbnail, empty if the player gives none.
    pub cover: Vec<u8>,
}

/// What the user can ask of the player. `Seek` takes a fraction of the track.
#[derive(Clone, Copy)]
pub enum Control {
    Toggle,
    Previous,
    Next,
    Seek(f32),
}

/// Access to the player of Spotify among those that Windows knows.
pub struct Player {
    manager: SessionManager,
}

impl Player {
    /// Asks Windows for its media sessions.
    pub fn open() -> Result<Self> {
        let manager: SessionManager = SessionManager::RequestAsync()?.join()?;
        Ok(Self { manager })
    }

    /// The session of Spotify, if it is open.
    fn session(&self) -> Option<Session> {
        self.manager
            .GetSessions()
            .ok()?
            .into_iter()
            .find(|session: &Session| {
                session
                    .SourceAppUserModelId()
                    .is_ok_and(|identifier| source_name(&identifier.to_string()) == SPOTIFY)
            })
    }

    /// What Spotify is playing or has paused, if it is open and has a track.
    pub fn track(&self) -> Option<Track> {
        let session: Session = self.session()?;
        read(&session)
            .ok()
            .filter(|track: &Track| !track.title.is_empty())
    }

    /// Passes a request on to Spotify, which may ignore it. Without it nothing is done.
    pub fn control(&self, control: Control) -> Result<()> {
        let Some(session) = self.session() else {
            return Ok(());
        };
        match control {
            Control::Toggle => session.TryTogglePlayPauseAsync()?.join()?,
            Control::Previous => session.TrySkipPreviousAsync()?.join()?,
            Control::Next => session.TrySkipNextAsync()?.join()?,
            Control::Seek(fraction) => {
                let timeline = session.GetTimelineProperties()?;
                let start: i64 = timeline.StartTime()?.Duration;
                let length: i64 = timeline.EndTime()?.Duration - start;
                let offset: i64 = (length as f64 * f64::from(fraction.clamp(0.0, 1.0))) as i64;
                session
                    .TryChangePlaybackPositionAsync(start + offset)?
                    .join()?
            }
        };
        Ok(())
    }
}

/// Everything about the track of a session.
fn read(session: &Session) -> Result<Track> {
    let properties: MediaProperties = session.TryGetMediaPropertiesAsync()?.join()?;
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let timeline = session.GetTimelineProperties()?;
    let playing: bool = info.PlaybackStatus()? == PlaybackStatus::Playing;
    let start: i64 = timeline.StartTime()?.Duration;
    let length: i64 = (timeline.EndTime()?.Duration - start).max(0);
    let elapsed: i64 = if playing {
        (now_ticks() - timeline.LastUpdatedTime()?.UniversalTime).max(0)
    } else {
        0
    };
    let position: i64 = (timeline.Position()?.Duration - start)
        .saturating_add(elapsed)
        .clamp(0, length);
    let artist: String = properties.Artist()?.to_string();
    Ok(Track {
        source: source_name(&session.SourceAppUserModelId()?.to_string()),
        title: properties.Title()?.to_string(),
        artist: if artist.is_empty() {
            properties.AlbumArtist()?.to_string()
        } else {
            artist
        },
        album: properties.AlbumTitle()?.to_string(),
        playing,
        position: duration(position),
        duration: duration(length),
        can_previous: controls.IsPreviousEnabled()?,
        can_next: controls.IsNextEnabled()?,
        can_seek: controls.IsPlaybackPositionEnabled()?,
        cover: cover(&properties).unwrap_or_default(),
    })
}

/// The encoded thumbnail of a track.
fn cover(properties: &MediaProperties) -> Result<Vec<u8>> {
    let stream: IRandomAccessStreamWithContentType =
        properties.Thumbnail()?.OpenReadAsync()?.join()?;
    let size: u64 = stream.Size()?;
    if size > COVER_LIMIT {
        return Ok(Vec::new());
    }
    let reader: DataReader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let loaded: u32 = reader.LoadAsync(size as u32)?.join()?;
    let mut bytes: Vec<u8> = vec![0; loaded as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// The current time as Windows counts it.
fn now_ticks() -> i64 {
    let since_1970: Duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds: i64 = since_1970.as_secs() as i64 + WINDOWS_EPOCH_SECONDS;
    seconds * TICKS_PER_SECOND + i64::from(since_1970.subsec_nanos() / 100)
}

/// A time span of Windows as a duration.
fn duration(ticks: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ticks).unwrap_or(0).saturating_mul(100))
}

/// A readable name for the application that an identifier of Windows stands for.
fn source_name(identifier: &str) -> String {
    let lower: String = identifier.to_lowercase();
    let known: [(&str, &str); 8] = [
        ("spotify", "Spotify"),
        ("chrome", "Chrome"),
        ("msedgewebview", "Koi"),
        ("msedge", "Edge"),
        ("308046b0af4a39cb", "Firefox"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("zunemusic", "Media Player"),
    ];
    if let Some((_, name)) = known
        .iter()
        .find(|(part, _): &&(&str, &str)| lower.contains(part))
    {
        return (*name).to_string();
    }
    let application: &str = identifier.rsplit('!').next().unwrap_or(identifier);
    application.trim_end_matches(".exe").to_string()
}
