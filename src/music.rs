//! Plays music in the Spotify app of this PC through its Web API, so that the window of the
//! app stays as it is.

use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, Url};
use serde_json::{Value, json};

use crate::launch;
use crate::spotify;

/// Address of the Web API of Spotify.
const API: &str = "https://api.spotify.com/v1";

/// Kind of device that Spotify gives to the app of a computer.
const COMPUTER: &str = "Computer";

/// Most times the devices are asked for while Spotify starts.
const DEVICE_ATTEMPTS: usize = 20;

/// Pause between two of those times.
const DEVICE_PAUSE: Duration = Duration::from_secs(1);

/// What can be asked to play.
#[derive(Clone, Copy)]
pub enum Kind {
    Song,
    Album,
    Artist,
    Playlist,
}

impl Kind {
    /// The kind that the model names, taking a song when it names none.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "" | "song" | "track" => Ok(Self::Song),
            "album" => Ok(Self::Album),
            "artist" => Ok(Self::Artist),
            "playlist" => Ok(Self::Playlist),
            other => Err(format!("unknown kind: {other}")),
        }
    }

    /// Name of the kind in the Web API.
    fn api_name(self) -> &'static str {
        match self {
            Self::Song => "track",
            Self::Album => "album",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
        }
    }
}

/// Plays the best result of that kind that Spotify finds for `query` and tells what started.
pub async fn play(query: &str, kind: Kind) -> Result<String, String> {
    let client: Client = spotify::client()?;
    let token: String = spotify::access_token().await?;
    let found: Value = search(&client, &token, query, kind).await?;
    let device: String = computer(&client, &token).await?;
    let address: Url = Url::parse_with_params(
        &format!("{API}/me/player/play"),
        [("device_id", device.as_str())],
    )
    .map_err(|error| error.to_string())?;
    let request: RequestBuilder = client
        .request(Method::PUT, address)
        .header(CONTENT_TYPE, "application/json")
        .body(playback(&found, kind).to_string());
    send(request, &token).await?;
    Ok(format!("now playing: {}", describe(&found)))
}

/// The first result of a search.
async fn search(client: &Client, token: &str, query: &str, kind: Kind) -> Result<Value, String> {
    let address: Url = Url::parse_with_params(
        &format!("{API}/search"),
        [("q", query), ("type", kind.api_name()), ("limit", "5")],
    )
    .map_err(|error| error.to_string())?;
    let answer: Value = read(client.get(address), token).await?;
    answer[format!("{}s", kind.api_name())]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|item: &&Value| item["uri"].is_string())
        .cloned()
        .ok_or_else(|| format!("Spotify found nothing for '{query}'"))
}

/// What to send to play a result. A song is played within its album, so that the music
/// goes on after it.
fn playback(found: &Value, kind: Kind) -> Value {
    match kind {
        Kind::Song => match found["album"]["uri"].as_str() {
            Some(album) => json!({ "context_uri": album, "offset": { "uri": found["uri"] } }),
            None => json!({ "uris": [found["uri"]] }),
        },
        Kind::Album | Kind::Artist | Kind::Playlist => json!({ "context_uri": found["uri"] }),
    }
}

/// The name of a result and, if it has one, who made it.
fn describe(found: &Value) -> String {
    let name: &str = found["name"].as_str().unwrap_or_default();
    match found["artists"][0]["name"].as_str() {
        Some(artist) => format!("{name} by {artist}"),
        None => name.to_string(),
    }
}

/// The device of the Spotify app of this PC, starting the app if it is closed.
async fn computer(client: &Client, token: &str) -> Result<String, String> {
    if let Some(device) = find_computer(client, token).await? {
        return Ok(device);
    }
    launch::open_address("spotify:")?;
    for _ in 0..DEVICE_ATTEMPTS {
        tokio::time::sleep(DEVICE_PAUSE).await;
        if let Some(device) = find_computer(client, token).await? {
            return Ok(device);
        }
    }
    Err("the Spotify app of this PC did not appear".to_string())
}

/// The computer among the devices of the account, preferring the one named as this PC.
async fn find_computer(client: &Client, token: &str) -> Result<Option<String>, String> {
    let answer: Value = read(client.get(format!("{API}/me/player/devices")), token).await?;
    let this_pc: String = std::env::var("COMPUTERNAME").unwrap_or_default();
    let computers: Vec<&Value> = answer["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|device: &&Value| device["type"] == COMPUTER && device["id"].is_string())
        .collect();
    let chosen: Option<&&Value> = computers
        .iter()
        .find(|device: &&&Value| {
            device["name"]
                .as_str()
                .is_some_and(|name: &str| name.eq_ignore_ascii_case(&this_pc))
        })
        .or_else(|| computers.first());
    Ok(chosen.and_then(|device: &&Value| device["id"].as_str().map(str::to_string)))
}

/// Sends a request that answers with data.
async fn read(request: RequestBuilder, token: &str) -> Result<Value, String> {
    let body: String = send(request, token)
        .await?
        .text()
        .await
        .map_err(|error: reqwest::Error| error.to_string())?;
    serde_json::from_str(&body).map_err(|error: serde_json::Error| error.to_string())
}

/// Sends a request with the token and explains a refusal.
async fn send(request: RequestBuilder, token: &str) -> Result<Response, String> {
    let response: Response = request
        .bearer_auth(token)
        .send()
        .await
        .map_err(|error: reqwest::Error| format!("could not reach Spotify: {error}"))?;
    let status: StatusCode = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let reason: String = response.text().await.unwrap_or_default();
    Err(format!("Spotify refused the request ({status}): {reason}"))
}
