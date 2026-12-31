//! Photos and videos that Koi puts on screen, found on the web through DuckDuckGo, with
//! Wikimedia Commons as a second source of photos, or taken from the workspace. It also
//! reads what a YouTube video says, which its web page does not hold as readable text.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::DynamicImage;
use reqwest::{Client, RequestBuilder, Response, Url};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::web;

/// Page that hands out the token of a search.
const SEARCH_PAGE: &str = "https://duckduckgo.com/";

/// Address of the image results.
const IMAGE_RESULTS: &str = "https://duckduckgo.com/i.js";

/// Address of the video results.
const VIDEO_RESULTS: &str = "https://duckduckgo.com/v.js";

/// Search of the free image library used when the first one refuses.
const COMMONS_SEARCH: &str = "https://commons.wikimedia.org/w/api.php";

/// Widest image asked of that library, in pixels.
const COMMONS_WIDTH: &str = "1280";

/// Address that describes a YouTube video and lists its subtitles.
const YOUTUBE_PLAYER: &str = "https://www.youtube.com/youtubei/v1/player";

/// Start that the address of the subtitles of a video must have.
const YOUTUBE_PREFIX: &str = "https://www.youtube.com/";

/// Client that the player is told it is asked by, the one whose subtitle addresses work.
const YOUTUBE_CLIENT: (&str, &str) = ("ANDROID", "20.10.38");

/// Characters of the identifier of a YouTube video.
const VIDEO_ID_LENGTH: usize = 11;

/// Languages of the subtitles that are preferred, the first one most.
const SUBTITLE_LANGUAGES: [&str; 2] = ["es", "en"];

/// Name sent with each request.
const USER_AGENT: &str = concat!("Koi/", env!("CARGO_PKG_VERSION"));

/// Longest time a request may take.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Times a search is tried before giving up.
const ATTEMPTS: usize = 3;

/// Pause before trying a search again.
const RETRY_DELAY: Duration = Duration::from_secs(1);

/// Most images shown at once from a search.
const IMAGES: usize = 4;

/// Most videos shown at once from a search.
const VIDEOS: usize = 2;

/// Most files shown at once from the workspace.
const FILES: usize = 6;

/// Largest file or download that is decoded, in bytes.
const MAX_BYTES: u64 = 15_000_000;

/// Longest side of the picture on a card, in pixels.
const PREVIEW_SIDE: u32 = 480;

/// Longest side of an enlarged picture, in pixels.
const FULL_SIDE: u32 = 1600;

/// Extensions of the images that can be decoded.
const IMAGE_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];

/// Extensions of the videos that the web view can play.
const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "webm", "m4v"];

/// Decoded image as rows of red, green, blue and alpha bytes.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Whether a card opens a still image or a video.
pub enum MediaKind {
    Image,
    Video { duration: String },
}

/// One photo or video on screen. The address is where its full content is.
pub struct MediaItem {
    pub title: String,
    pub kind: MediaKind,
    pub address: String,
    pub preview: Option<Picture>,
}

/// Change that a tool asks of what is on screen.
pub enum Screen {
    Show(Vec<MediaItem>),
    Play,
    Pause,
    Close,
}

/// A result before its preview has been downloaded.
struct Found {
    title: String,
    kind: MediaKind,
    address: String,
    preview: String,
}

/// Searches photos and videos about a subject and downloads their previews. It succeeds
/// if it finds either.
pub async fn search(query: &str) -> Result<Vec<MediaItem>, String> {
    let client: Client = client()?;
    let images: Result<Vec<Value>, String> = results(&client, IMAGE_RESULTS, query).await;
    let videos: Result<Vec<Value>, String> = results(&client, VIDEO_RESULTS, query).await;
    let mut photos: Vec<Found> = images
        .unwrap_or_default()
        .iter()
        .filter_map(found_image)
        .take(IMAGES)
        .collect();
    if photos.is_empty() {
        photos = retried(|| commons_images(&client, query))
            .await
            .unwrap_or_default();
    }
    let found: Vec<Found> = photos
        .into_iter()
        .chain(
            videos
                .unwrap_or_default()
                .iter()
                .filter_map(found_video)
                .take(VIDEOS),
        )
        .collect();
    if found.is_empty() {
        return Err("no photos or videos were found".to_string());
    }
    Ok(with_previews(client, found).await)
}

/// The images and videos of a folder of the workspace, or a single one of its files.
pub fn files(path: &Path) -> Result<Vec<MediaItem>, String> {
    let paths: Vec<PathBuf> = if path.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|error: std::io::Error| error.to_string())?
            .flatten()
            .map(|entry: fs::DirEntry| entry.path())
            .collect();
        entries.sort();
        entries
    } else {
        vec![path.to_path_buf()]
    };
    let items: Vec<MediaItem> = paths
        .iter()
        .filter_map(|path: &PathBuf| file_item(path))
        .take(FILES)
        .collect();
    if items.is_empty() {
        return Err("there are no images or videos there".to_string());
    }
    Ok(items)
}

/// Downloads or reads the image at an address, for showing it large.
pub async fn full_picture(address: &str) -> Result<Picture, String> {
    let url: Url = Url::parse(address).map_err(|error| error.to_string())?;
    let bytes: Vec<u8> = match url.to_file_path() {
        Ok(path) => read_file(&path)?,
        Err(()) => download(&client()?, address).await?,
    };
    decode(&bytes, FULL_SIDE)
}

/// The identifier of the YouTube video at an address, if it is the address of one.
pub fn video_id(address: &str) -> Option<String> {
    let url: Url = Url::parse(address).ok()?;
    let host: &str = url.host_str()?;
    let host: &str = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(host);
    let mut segments: std::str::Split<'_, char> = url.path().trim_start_matches('/').split('/');
    let first: &str = segments.next()?;
    let id: String = match (host, first) {
        ("youtu.be", id) => id.to_string(),
        ("youtube.com", "watch") => url
            .query_pairs()
            .find(|(key, _)| key == "v")?
            .1
            .into_owned(),
        ("youtube.com", "shorts" | "live" | "embed") => segments.next()?.to_string(),
        _ => return None,
    };
    let valid: bool = id.len() == VIDEO_ID_LENGTH
        && id
            .chars()
            .all(|next: char| next.is_ascii_alphanumeric() || next == '-' || next == '_');
    valid.then_some(id)
}

/// The title, channel, length, description and subtitles of a YouTube video.
pub async fn read_video(id: &str) -> Result<String, String> {
    let client: Client = client()?;
    let (name, version): (&str, &str) = YOUTUBE_CLIENT;
    let question: Value = serde_json::json!({
        "context": { "client": { "clientName": name, "clientVersion": version } },
        "videoId": id,
    });
    let body: String = send(
        client
            .post(YOUTUBE_PLAYER)
            .header("Content-Type", "application/json")
            .body(question.to_string()),
    )
    .await?
    .text()
    .await
    .map_err(|error: reqwest::Error| error.to_string())?;
    let answer: Value =
        serde_json::from_str(&body).map_err(|error: serde_json::Error| error.to_string())?;
    let details: &Value = &answer["videoDetails"];
    let Some(title) = details["title"].as_str() else {
        return Err("YouTube gave no information about that video".to_string());
    };
    let seconds: u64 = details["lengthSeconds"]
        .as_str()
        .and_then(|length: &str| length.parse().ok())
        .unwrap_or_default();
    let subtitles: String = subtitles(&client, &answer)
        .await
        .unwrap_or_else(|| "This video has no subtitles that can be read.".to_string());
    Ok(format!(
        "YouTube video: {title}\nChannel: {}\nLength: {}:{:02}\n\nDescription:\n{}\n\n\
         Subtitles:\n{subtitles}",
        details["author"].as_str().unwrap_or_default(),
        seconds / 60,
        seconds % 60,
        details["shortDescription"].as_str().unwrap_or_default(),
    ))
}

/// What is said in a video, preferring the subtitles written by a person to the automatic
/// ones and then the preferred languages.
async fn subtitles(client: &Client, answer: &Value) -> Option<String> {
    let tracks: &Vec<Value> =
        answer["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"].as_array()?;
    let track: &Value = tracks.iter().min_by_key(|track: &&Value| {
        let automatic: bool = track["kind"].as_str() == Some("asr");
        let language: usize = SUBTITLE_LANGUAGES
            .iter()
            .position(|code: &&str| track["languageCode"].as_str() == Some(*code))
            .unwrap_or(SUBTITLE_LANGUAGES.len());
        (automatic, language)
    })?;
    let address: &str = track["baseUrl"]
        .as_str()
        .filter(|address: &&str| address.starts_with(YOUTUBE_PREFIX))?;
    let body: String = send(client.get(address)).await.ok()?.text().await.ok()?;
    Some(web::plain_text(&body)).filter(|text: &String| !text.is_empty())
}

/// Client that gives up after a while.
fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .map_err(|error: reqwest::Error| error.to_string())
}

/// Sends a request and returns the response if it succeeded.
async fn send(request: RequestBuilder) -> Result<Response, String> {
    request
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(|error: reqwest::Error| format!("search failed: {error}"))
}

/// Token that the result addresses require for a query.
async fn search_token(client: &Client, query: &str) -> Result<String, String> {
    let url: Url =
        Url::parse_with_params(SEARCH_PAGE, [("q", query)]).map_err(|error| error.to_string())?;
    let page: String = send(client.get(url))
        .await?
        .text()
        .await
        .map_err(|error: reqwest::Error| error.to_string())?;
    page.split_once("vqd=")
        .map(|(_, rest): (&str, &str)| {
            rest.trim_start_matches(['"', '\''])
                .chars()
                .take_while(|character: &char| character.is_ascii_digit() || *character == '-')
                .collect::<String>()
        })
        .filter(|token: &String| !token.is_empty())
        .ok_or_else(|| "the search page gave no token".to_string())
}

/// Entries of one of the result addresses.
async fn results(client: &Client, address: &str, query: &str) -> Result<Vec<Value>, String> {
    retried(|| request_results(client, address, query)).await
}

/// Makes a request again while it fails, since both sources refuse one now and then.
async fn retried<T, Attempt: Future<Output = Result<T, String>>>(
    attempt: impl Fn() -> Attempt,
) -> Result<T, String> {
    let mut outcome: Result<T, String> = attempt().await;
    for _ in 1..ATTEMPTS {
        if outcome.is_ok() {
            break;
        }
        tokio::time::sleep(RETRY_DELAY).await;
        outcome = attempt().await;
    }
    outcome
}

/// Asks one of the result addresses once, with a fresh token.
async fn request_results(
    client: &Client,
    address: &str,
    query: &str,
) -> Result<Vec<Value>, String> {
    let token: String = search_token(client, query).await?;
    let parameters: [(&str, &str); 4] = [("o", "json"), ("q", query), ("vqd", &token), ("p", "1")];
    let url: Url =
        Url::parse_with_params(address, parameters).map_err(|error| error.to_string())?;
    let body: String = send(
        client
            .get(url)
            .header("Referer", SEARCH_PAGE)
            .header("Accept", "application/json")
            .header("Accept-Language", "en-US,en;q=0.9"),
    )
    .await?
    .text()
    .await
    .map_err(|error: reqwest::Error| error.to_string())?;
    let mut answer: Value =
        serde_json::from_str(&body).map_err(|error: serde_json::Error| error.to_string())?;
    match answer["results"].take() {
        Value::Array(entries) => Ok(entries),
        _ => Err("the search returned no readable results".to_string()),
    }
}

/// Photos about a subject from Wikimedia Commons.
async fn commons_images(client: &Client, query: &str) -> Result<Vec<Found>, String> {
    let parameters: [(&str, &str); 9] = [
        ("action", "query"),
        ("format", "json"),
        ("generator", "search"),
        ("gsrnamespace", "6"),
        ("gsrsearch", query),
        ("gsrlimit", "12"),
        ("prop", "imageinfo"),
        ("iiprop", "url"),
        ("iiurlwidth", COMMONS_WIDTH),
    ];
    let url: Url =
        Url::parse_with_params(COMMONS_SEARCH, parameters).map_err(|error| error.to_string())?;
    let body: String = send(client.get(url))
        .await?
        .text()
        .await
        .map_err(|error: reqwest::Error| error.to_string())?;
    let answer: Value =
        serde_json::from_str(&body).map_err(|error: serde_json::Error| error.to_string())?;
    if let Some(error) = answer["error"]["info"].as_str() {
        return Err(error.to_string());
    }
    let pages: Vec<&Value> = answer["query"]["pages"]
        .as_object()
        .map(|pages: &serde_json::Map<String, Value>| pages.values().collect())
        .unwrap_or_default();
    Ok(pages
        .into_iter()
        .filter_map(found_commons_image)
        .take(IMAGES)
        .collect())
}

/// Reads one page of the image library.
fn found_commons_image(page: &Value) -> Option<Found> {
    let title: &str = page["title"].as_str()?.trim_start_matches("File:");
    let (name, extension): (&str, &str) = title.rsplit_once('.')?;
    if !IMAGE_EXTENSIONS.contains(&extension.to_lowercase().as_str()) {
        return None;
    }
    let address: String = secure(page["imageinfo"][0]["thumburl"].as_str()?)?;
    Some(Found {
        title: name.to_string(),
        kind: MediaKind::Image,
        preview: address.clone(),
        address,
    })
}

/// Reads one image result.
fn found_image(entry: &Value) -> Option<Found> {
    Some(Found {
        title: entry["title"].as_str()?.to_string(),
        kind: MediaKind::Image,
        address: secure(entry["image"].as_str()?)?,
        preview: secure(entry["thumbnail"].as_str()?)?,
    })
}

/// Reads one video result, preferring the address made for embedding.
fn found_video(entry: &Value) -> Option<Found> {
    let address: &str = entry["embed_url"]
        .as_str()
        .filter(|address: &&str| !address.is_empty())
        .or_else(|| entry["content"].as_str())?;
    Some(Found {
        title: entry["title"].as_str()?.to_string(),
        kind: MediaKind::Video {
            duration: entry["duration"].as_str().unwrap_or_default().to_string(),
        },
        address: secure(address)?,
        preview: secure(entry["images"]["medium"].as_str()?)?,
    })
}

/// The address, only if it travels encrypted.
fn secure(address: &str) -> Option<String> {
    address.starts_with("https://").then(|| address.to_string())
}

/// Downloads the previews at the same time, keeping the order of the results.
async fn with_previews(client: Client, found: Vec<Found>) -> Vec<MediaItem> {
    let mut downloads: JoinSet<(usize, MediaItem)> = JoinSet::new();
    for (index, result) in found.into_iter().enumerate() {
        let client: Client = client.clone();
        downloads.spawn(async move {
            let preview: Option<Picture> = download(&client, &result.preview)
                .await
                .and_then(|bytes: Vec<u8>| decode(&bytes, PREVIEW_SIDE))
                .ok();
            let item: MediaItem = MediaItem {
                title: result.title,
                kind: result.kind,
                address: result.address,
                preview,
            };
            (index, item)
        });
    }
    let mut items: Vec<(usize, MediaItem)> = downloads.join_all().await;
    items.sort_by_key(|(index, _): &(usize, MediaItem)| *index);
    items.into_iter().map(|(_, item)| item).collect()
}

/// Content of an address, refusing what is too large to show.
async fn download(client: &Client, address: &str) -> Result<Vec<u8>, String> {
    let mut response: Response = send(client.get(address)).await?;
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error: reqwest::Error| error.to_string())?
    {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MAX_BYTES {
            return Err("the file is too large".to_string());
        }
    }
    Ok(bytes)
}

/// Content of a file, refusing what is too large to show.
fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let size: u64 = fs::metadata(path)
        .map_err(|error: std::io::Error| error.to_string())?
        .len();
    if size > MAX_BYTES {
        return Err("the file is too large".to_string());
    }
    fs::read(path).map_err(|error: std::io::Error| error.to_string())
}

/// Decodes an image and shrinks it to fit within a square of the given side.
pub fn decode(bytes: &[u8], side: u32) -> Result<Picture, String> {
    let image: DynamicImage =
        image::load_from_memory(bytes).map_err(|error: image::ImageError| error.to_string())?;
    let image: DynamicImage = if image.width() > side || image.height() > side {
        image.thumbnail(side, side)
    } else {
        image
    };
    let pixels: image::RgbaImage = image.into_rgba8();
    Ok(Picture {
        width: pixels.width(),
        height: pixels.height(),
        pixels: pixels.into_raw(),
    })
}

/// A card for a file of the workspace, if it is an image or a video.
fn file_item(path: &Path) -> Option<MediaItem> {
    let extension: String = path.extension()?.to_str()?.to_lowercase();
    let is_video: bool = VIDEO_EXTENSIONS.contains(&extension.as_str());
    if !is_video && !IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        return None;
    }
    let plain: String = path.display().to_string();
    let plain: &str = plain.strip_prefix(r"\\?\").unwrap_or(&plain);
    let preview: Option<Picture> = (!is_video)
        .then(|| {
            read_file(path)
                .and_then(|bytes: Vec<u8>| decode(&bytes, PREVIEW_SIDE))
                .ok()
        })
        .flatten();
    Some(MediaItem {
        title: path.file_name()?.to_string_lossy().into_owned(),
        kind: if is_video {
            MediaKind::Video {
                duration: String::new(),
            }
        } else {
            MediaKind::Image
        },
        address: Url::from_file_path(plain).ok()?.to_string(),
        preview,
    })
}
