//! Puts the photos and videos on screen and plays the videos in a web view laid over
//! the window.

use std::borrow::Cow;
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use koi::media::{self, MediaItem, MediaKind, Picture, Screen as Change};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel,
    Weak,
};
use tokio::runtime::Handle;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::http::{HeaderValue, Response, header::CONTENT_TYPE};
use wry::{
    NewWindowResponse, Rect, Theme as WebTheme, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::{AppWindow, MediaCard, Screen};

/// Scheme of the page that holds an embedded video. YouTube refuses to play unless the
/// page around its player tells where it comes from.
const PLAYER_SCHEME: &str = "koi";

/// Address of that page, which Windows serves from the scheme above.
const PLAYER_PAGE: &str = "https://koi.localhost/";

/// Pause between the checks that keep the web view over its frame.
const PLACEMENT_INTERVAL: Duration = Duration::from_millis(30);

/// What is on screen. It lives on the thread of the interface.
#[derive(Default)]
struct Shown {
    items: Vec<MediaItem>,
    player: Option<WebView>,
    context: Option<WebContext>,
    profile: PathBuf,
    placement: Timer,
    dark: Option<bool>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
}

/// Applies what a tool asked for.
pub fn present(window: &AppWindow, change: Change) {
    match change {
        Change::Show(items) => show(window, items),
        Change::Play => run("play"),
        Change::Pause => run("pause"),
        Change::Close => shrink(window),
    }
}

/// Takes every card off the screen.
pub fn dismiss(window: &AppWindow) {
    show(window, Vec::new());
}

/// Replaces the cards.
fn show(window: &AppWindow, items: Vec<MediaItem>) {
    shrink(window);
    let cards: Vec<MediaCard> = items.iter().map(card).collect();
    window
        .global::<Screen>()
        .set_items(ModelRc::new(VecModel::from(cards)));
    SHOWN.with_borrow_mut(|shown: &mut Shown| shown.items = items);
}

/// An item as its card shows it.
fn card(item: &MediaItem) -> MediaCard {
    let (video, duration): (bool, &str) = match &item.kind {
        MediaKind::Image => (false, ""),
        MediaKind::Video { duration } => (true, duration),
    };
    MediaCard {
        title: item.title.as_str().into(),
        picture: item.preview.as_ref().map(image).unwrap_or_default(),
        video,
        duration: duration.into(),
    }
}

/// A decoded picture as the interface draws it.
pub fn image(picture: &Picture) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &picture.pixels,
        picture.width,
        picture.height,
    ))
}

/// Makes the web view light or dark as the window is, or follow Windows with `None`.
pub fn set_dark(dark: Option<bool>) {
    SHOWN.with_borrow_mut(|shown: &mut Shown| {
        shown.dark = dark;
        if let Some(player) = &shown.player {
            let _ = player.set_theme(web_theme(dark));
        }
    });
}

/// The theme of the web view for a light, dark or unforced window.
fn web_theme(dark: Option<bool>) -> WebTheme {
    match dark {
        Some(true) => WebTheme::Dark,
        Some(false) => WebTheme::Light,
        None => WebTheme::Auto,
    }
}

/// Closes the viewer and stops its video.
fn shrink(window: &AppWindow) {
    window.global::<Screen>().set_open(-1);
    SHOWN.with_borrow_mut(|shown: &mut Shown| {
        shown.placement.stop();
        shown.player = None;
    });
}

/// Plays or pauses the video on screen, if there is one. `action` is `play` or `pause`.
fn run(action: &str) {
    let script: String =
        format!("window.koi ? koi('{action}') : document.querySelector('video')?.{action}()");
    SHOWN.with_borrow(|shown: &Shown| {
        if let Some(player) = &shown.player {
            let _ = player.evaluate_script(&script);
        }
    });
}

/// Opens the viewer on one of the cards.
fn enlarge(window: &AppWindow, index: usize, runtime: &Handle) {
    shrink(window);
    let chosen: Option<(String, bool, Image)> = SHOWN.with_borrow(|shown: &Shown| {
        shown.items.get(index).map(|item: &MediaItem| {
            let video: bool = matches!(item.kind, MediaKind::Video { .. });
            (item.address.clone(), video, card(item).picture)
        })
    });
    let Some((address, video, preview)) = chosen else {
        return;
    };
    let screen: Screen<'_> = window.global::<Screen>();
    screen.set_large(preview);
    screen.set_open(index as i32);
    if video {
        play_later(window, address);
    } else {
        load_large(window, index as i32, address, runtime);
    }
}

/// Replaces the preview in the viewer with the full picture once it arrives.
fn load_large(window: &AppWindow, index: i32, address: String, runtime: &Handle) {
    let handle: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        let Ok(picture) = media::full_picture(&address).await else {
            return;
        };
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            let screen: Screen<'_> = window.global::<Screen>();
            if screen.get_open() == index {
                screen.set_large(image(&picture));
            }
        });
    });
}

/// Creates the web view after the current event, because creating it runs the message
/// loop of Windows.
fn play_later(window: &AppWindow, address: String) {
    let handle: Weak<AppWindow> = window.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        let Some(window) = handle.upgrade() else {
            return;
        };
        if let Err(error) = play(&window, &address) {
            window.set_error_text(format!("Could not play the video: {error}").into());
        }
    });
}

/// Lays a web view over the frame of the viewer and keeps it there.
fn play(window: &AppWindow, address: &str) -> Result<(), String> {
    let (mut context, profile): (WebContext, PathBuf) =
        SHOWN.with_borrow_mut(|shown: &mut Shown| {
            let profile: PathBuf = shown.profile.clone();
            let context: WebContext = shown
                .context
                .take()
                .unwrap_or_else(|| WebContext::new(Some(profile.clone())));
            (context, profile)
        });
    let embedded: Option<String> = address
        .starts_with("https://")
        .then(|| player_page(address));
    let theme: WebTheme = SHOWN.with_borrow(|shown: &Shown| web_theme(shown.dark));
    let built: Option<wry::Result<WebView>> =
        window.window().with_winit_window(|parent: &WinitWindow| {
            let builder: WebViewBuilder<'_> = WebViewBuilder::new_with_web_context(&mut context)
                .with_bounds(frame(window))
                .with_autoplay(true)
                .with_https_scheme(true)
                .with_theme(theme)
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny);
            match embedded {
                Some(page) => builder
                    .with_custom_protocol(PLAYER_SCHEME.to_string(), move |_, _| {
                        html_response(&page)
                    })
                    .with_url(PLAYER_PAGE)
                    .build_as_child(parent),
                None => builder.with_url(address).build_as_child(parent),
            }
        });
    let result: Result<WebView, String> = match built {
        Some(view) => view.map_err(|error: wry::Error| error.to_string()),
        None => Err(format!("the window is not ready ({})", profile.display())),
    };
    SHOWN.with_borrow_mut(|shown: &mut Shown| shown.context = Some(context));
    keep_placed(window, result?);
    Ok(())
}

/// Page that holds the player of a video and passes `play` and `pause` on to it.
fn player_page(address: &str) -> String {
    let separator: char = if address.contains('?') { '&' } else { '?' };
    let source: String = format!("{address}{separator}enablejsapi=1")
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    format!(
        "<!doctype html><meta charset=\"utf-8\">\
         <style>html,body,iframe{{margin:0;width:100%;height:100%;border:0;background:#000;\
         overflow:hidden}}\
         </style>\
         <iframe src=\"{source}\" allow=\"autoplay; encrypted-media; fullscreen\" \
         referrerpolicy=\"strict-origin-when-cross-origin\"></iframe>\
         <script>function koi(action){{document.querySelector('iframe').contentWindow\
         .postMessage(JSON.stringify({{event:'command',func:action+'Video',args:[]}}),'*')}}\
         </script>"
    )
}

/// The page as the web view receives it.
fn html_response(page: &str) -> Response<Cow<'static, [u8]>> {
    let mut response: Response<Cow<'static, [u8]>> =
        Response::new(Cow::Owned(page.as_bytes().to_vec()));
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("text/html"));
    response
}

/// Stores the web view and moves it with its frame as the window changes.
fn keep_placed(window: &AppWindow, player: WebView) {
    let handle: Weak<AppWindow> = window.as_weak();
    SHOWN.with_borrow_mut(|shown: &mut Shown| {
        shown.player = Some(player);
        shown
            .placement
            .start(TimerMode::Repeated, PLACEMENT_INTERVAL, move || {
                if let Some(window) = handle.upgrade() {
                    place(&window);
                }
            });
    });
}

/// Puts the web view over its frame, hiding it while something else must cover it.
fn place(window: &AppWindow) {
    SHOWN.with_borrow(|shown: &Shown| {
        if let Some(player) = &shown.player {
            let _ = player.set_visible(!window.get_video_covered());
            let _ = player.set_bounds(frame(window));
        }
    });
}

/// Where the video goes, in physical pixels of the window.
fn frame(window: &AppWindow) -> Rect {
    let scale: f32 = window.window().scale_factor();
    let pixels = |length: f32| -> i32 { (length * scale).round() as i32 };
    Rect {
        position: PhysicalPosition::new(pixels(window.get_video_x()), pixels(window.get_video_y()))
            .into(),
        size: PhysicalSize::new(
            pixels(window.get_video_width()),
            pixels(window.get_video_height()),
        )
        .into(),
    }
}

/// Reacts to the clicks on the cards and the viewer. The web view keeps its files in
/// the data folder.
pub fn connect(window: &AppWindow, runtime: Handle, data: PathBuf) {
    SHOWN.with_borrow_mut(|shown: &mut Shown| shown.profile = data.join("webview"));
    let screen: Screen<'_> = window.global::<Screen>();

    let handle: Weak<AppWindow> = window.as_weak();
    screen.on_enlarge(move |index: i32| {
        if let (Some(window), Ok(index)) = (handle.upgrade(), usize::try_from(index)) {
            enlarge(&window, index, &runtime);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    screen.on_shrink(move || {
        if let Some(window) = handle.upgrade() {
            shrink(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    screen.on_dismiss(move || {
        if let Some(window) = handle.upgrade() {
            dismiss(&window);
        }
    });
}
