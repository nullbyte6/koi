//! Plays music in the Spotify app of this PC: opens its search and presses the play button
//! of the best result through the accessibility interface of Windows, so that neither an
//! account key nor another service is needed.

use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationElementArray, IUIAutomationInvokePattern, TreeScope_Children,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_InvokePatternId,
    UIA_LandmarkTypePropertyId, UIA_MainLandmarkTypeId,
};
use windows::core::PWSTR;

use crate::launch;
use crate::player::{Player, Track};
use crate::translation;

/// Executable of the Spotify app.
const EXECUTABLE: &str = "\\spotify.exe";

/// Longest wait for Spotify to show the results, which includes starting it.
const RESULTS_TIMEOUT: Duration = Duration::from_secs(20);

/// Time Spotify takes at least to replace the page it shows with the results.
const NAVIGATION_TIME: Duration = Duration::from_millis(1500);

/// Pause between two looks at Spotify.
const POLL_PAUSE: Duration = Duration::from_millis(500);

/// Longest wait for the music to start after pressing play.
const START_TIMEOUT: Duration = Duration::from_secs(6);

/// Button of a search result, and whether pressing it would pause what is already playing.
struct ResultButton {
    element: IUIAutomationElement,
    name: String,
    pauses: bool,
}

/// Keeps COM ready on this thread until dropped.
struct ComSession;

impl ComSession {
    /// Prepares COM, which the accessibility interface needs.
    fn start() -> Result<Self, String> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(describe)?;
        Ok(Self)
    }
}

impl Drop for ComSession {
    /// Releases COM.
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Plays the best result that Spotify finds for `query` and tells what started. It blocks
/// while Spotify loads.
pub fn play(query: &str) -> Result<String, String> {
    let _com: ComSession = ComSession::start()?;
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map_err(describe)?;
    launch::open_address(&search_address(query))?;
    let button: ResultButton = wait_for_result(&automation)?;
    if !button.pauses {
        press(&button.element).map_err(describe)?;
    }
    wait_for_music()
}

/// Address that opens the search of the Spotify app.
fn search_address(query: &str) -> String {
    let encoded: String = query
        .trim()
        .bytes()
        .map(|byte: u8| {
            if byte.is_ascii_alphanumeric() {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    format!("spotify:search:{encoded}")
}

/// Waits until the first play button of the page stays the same between two looks, so
/// that one of the page shown before is not pressed.
fn wait_for_result(automation: &IUIAutomation) -> Result<ResultButton, String> {
    let deadline: Instant = Instant::now() + RESULTS_TIMEOUT;
    let mut previous: Option<String> = None;
    thread::sleep(NAVIGATION_TIME);
    while Instant::now() < deadline {
        let found: Option<ResultButton> = first_result(automation).unwrap_or_default();
        match found {
            Some(button) if previous.as_ref() == Some(&button.name) => return Ok(button),
            found => previous = found.map(|button: ResultButton| button.name),
        }
        thread::sleep(POLL_PAUSE);
    }
    Err("Spotify did not show a result that can be played".to_string())
}

/// The first button that plays or pauses in the main part of the window of Spotify, which
/// is the one of the best result of a search.
fn first_result(automation: &IUIAutomation) -> windows::core::Result<Option<ResultButton>> {
    let Some(window) = spotify_window(automation)? else {
        return Ok(None);
    };
    let is_main: IUIAutomationCondition = unsafe {
        automation.CreatePropertyCondition(
            UIA_LandmarkTypePropertyId,
            &VARIANT::from(UIA_MainLandmarkTypeId.0),
        )
    }?;
    let is_button: IUIAutomationCondition = unsafe {
        automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_ButtonControlTypeId.0),
        )
    }?;
    let main: IUIAutomationElement = unsafe { window.FindFirst(TreeScope_Descendants, &is_main) }?;
    let buttons: IUIAutomationElementArray =
        unsafe { main.FindAll(TreeScope_Descendants, &is_button) }?;
    let play_words: Vec<&str> = translation::variants("Keyword", "play");
    let pause_words: Vec<&str> = translation::variants("Keyword", "pause");
    for index in 0..unsafe { buttons.Length() }? {
        let element: IUIAutomationElement = unsafe { buttons.GetElement(index) }?;
        let name: String = unsafe { element.CurrentName() }?.to_string();
        let pauses: bool = starts_with_any(&name, &pause_words);
        if pauses || starts_with_any(&name, &play_words) {
            return Ok(Some(ResultButton {
                element,
                name,
                pauses,
            }));
        }
    }
    Ok(None)
}

/// Whether the first word of the name of a button is one of these, in lowercase.
fn starts_with_any(name: &str, words: &[&str]) -> bool {
    name.split_whitespace()
        .next()
        .is_some_and(|first: &str| words.contains(&first.to_lowercase().as_str()))
}

/// The window of the Spotify app, if it is on the desktop.
fn spotify_window(
    automation: &IUIAutomation,
) -> windows::core::Result<Option<IUIAutomationElement>> {
    let desktop: IUIAutomationElement = unsafe { automation.GetRootElement() }?;
    let any: IUIAutomationCondition = unsafe { automation.CreateTrueCondition() }?;
    let windows: IUIAutomationElementArray = unsafe { desktop.FindAll(TreeScope_Children, &any) }?;
    for index in 0..unsafe { windows.Length() }? {
        let window: IUIAutomationElement = unsafe { windows.GetElement(index) }?;
        let process: i32 = unsafe { window.CurrentProcessId() }?;
        if is_spotify(process.unsigned_abs()) {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

/// Whether the process runs the Spotify app.
fn is_spotify(process: u32) -> bool {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) })
    else {
        return false;
    };
    let path: Option<String> = executable_path(handle);
    let _: windows::core::Result<()> = unsafe { CloseHandle(handle) };
    path.is_some_and(|path: String| path.to_lowercase().ends_with(EXECUTABLE))
}

/// Path of the executable of an open process.
fn executable_path(process: HANDLE) -> Option<String> {
    let mut buffer: [u16; 1024] = [0; 1024];
    let mut length: u32 = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// Presses a button as a click would, without moving the pointer.
fn press(button: &IUIAutomationElement) -> windows::core::Result<()> {
    let pattern: IUIAutomationInvokePattern =
        unsafe { button.GetCurrentPatternAs(UIA_InvokePatternId) }?;
    unsafe { pattern.Invoke() }
}

/// Waits for Spotify to report that it is playing and describes the track.
fn wait_for_music() -> Result<String, String> {
    let player: Player = Player::open().map_err(describe)?;
    let deadline: Instant = Instant::now() + START_TIMEOUT;
    thread::sleep(NAVIGATION_TIME);
    loop {
        if let Some(track) = player.track().filter(|track: &Track| track.playing) {
            return Ok(format!("now playing: {} by {}", track.title, track.artist));
        }
        if Instant::now() >= deadline {
            return Err("play was pressed but Spotify did not start".to_string());
        }
        thread::sleep(POLL_PAUSE);
    }
}

/// Text of an error of Windows.
fn describe(error: windows::core::Error) -> String {
    format!("could not control Spotify: {error}")
}
