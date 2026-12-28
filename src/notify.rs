//! Windows notifications, shown under the name and with the logo of Koi.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::Collections::ValueSet;
use windows::Foundation::{IReference, TypedEventHandler};
use windows::UI::Notifications::{
    ToastActivatedEventArgs, ToastNotification, ToastNotificationManager,
};
use windows::core::{HSTRING, IInspectable, Interface, Ref};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

/// Identity under which Windows groups the notifications of Koi.
const APP_ID: &str = "Nullbyte.Koi";

/// Longest text of a notification, in characters.
const TEXT_LENGTH: usize = 200;

/// Minutes that the snooze button postpones.
const SNOOZE_MINUTES: i64 = 10;

/// Image of the logo, which every notification shows.
static LOGO: OnceLock<PathBuf> = OnceLock::new();

/// Texts of the buttons of a due notification, in the language of the interface.
pub struct Labels<'a> {
    pub accept: &'a str,
    pub snooze: &'a str,
    pub delay: &'a str,
    pub done: &'a str,
    pub hour: &'a str,
    pub six_hours: &'a str,
    pub day: &'a str,
}

/// What the user asks for on a due notification. Accepting it asks for nothing.
#[derive(Clone, Copy)]
pub enum Response {
    Done,
    Postpone(i64),
}

/// Tells Windows the name and the icon of the notifications, which an application
/// without an installer has to do itself. The logo is written into the data folder.
pub fn register(data: &Path) -> std::io::Result<()> {
    let logo: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
    let logo_path: PathBuf = data.join("icon.png");
    fs::write(&logo_path, logo)?;
    let (key, _): (RegKey, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
    key.set_value("DisplayName", &"Koi")?;
    key.set_value("IconUri", &logo_path.as_os_str())?;
    LOGO.get_or_init(|| logo_path);
    Ok(())
}

/// Shows a notification. A failure is returned so that the window can report it.
pub fn show(title: &str, text: &str) -> Result<(), String> {
    display(&document(title, text, ""), None).map_err(describe)
}

/// Shows a notification that stays on screen with buttons to accept, snooze, delay or
/// complete it. `on_response` runs when the user asks for a change while Koi is open.
pub fn show_due(
    title: &str,
    text: &str,
    labels: &Labels<'_>,
    on_response: impl Fn(Response) + Send + 'static,
) -> Result<(), String> {
    let handler: TypedEventHandler<ToastNotification, IInspectable> = TypedEventHandler::new(
        move |_: Ref<'_, ToastNotification>, arguments: Ref<'_, IInspectable>| {
            if let Some(response) = arguments.as_ref().and_then(read_response) {
                on_response(response);
            }
            Ok(())
        },
    );
    display(&document(title, text, &actions(labels)), Some(&handler)).map_err(describe)
}

/// Explains why a notification could not be shown.
fn describe(error: windows::core::Error) -> String {
    format!("Could not show the notification: {error}")
}

/// Hands a notification to Windows.
fn display(
    xml: &str,
    on_activated: Option<&TypedEventHandler<ToastNotification, IInspectable>>,
) -> windows::core::Result<()> {
    let document: XmlDocument = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    let toast: ToastNotification = ToastNotification::CreateToastNotification(&document)?;
    if let Some(handler) = on_activated {
        toast.Activated(handler)?;
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
}

/// Describes a notification with the logo. One with actions stays until answered.
fn document(title: &str, text: &str, actions: &str) -> String {
    let shortened: String = text.chars().take(TEXT_LENGTH).collect();
    let logo: String = LOGO.get().map_or_else(String::new, |path: &PathBuf| {
        let source: String = escape(&format!("file:///{}", path.display()));
        format!(r#"<image placement="appLogoOverride" src="{source}"/>"#)
    });
    let scenario: &str = if actions.is_empty() {
        ""
    } else {
        r#" scenario="reminder""#
    };
    format!(
        "<toast{scenario}><visual><binding template=\"ToastGeneric\">{logo}<text>{}</text>\
         <text>{}</text></binding></visual>{actions}</toast>",
        escape(title),
        escape(&shortened)
    )
}

/// The list of delays and the buttons of a due notification.
fn actions(labels: &Labels<'_>) -> String {
    let hour: String = escape(labels.hour);
    let six_hours: String = escape(labels.six_hours);
    let day: String = escape(labels.day);
    let accept: String = escape(labels.accept);
    let snooze: String = escape(labels.snooze);
    let delay: String = escape(labels.delay);
    let done: String = escape(labels.done);
    format!(
        r#"<actions>
<input id="delay" type="selection" defaultInput="60">
<selection id="60" content="{hour}"/>
<selection id="360" content="{six_hours}"/>
<selection id="1440" content="{day}"/>
</input>
<action activationType="system" arguments="dismiss" content="{accept}"/>
<action arguments="snooze" content="{snooze}"/>
<action arguments="delay" content="{delay}"/>
<action arguments="done" content="{done}"/>
</actions>"#
    )
}

/// Writes a text so that it can be put inside the XML of a notification.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Reads which button was pressed. A click elsewhere on the notification asks for nothing.
fn read_response(arguments: &IInspectable) -> Option<Response> {
    let activation: ToastActivatedEventArgs = arguments.cast().ok()?;
    match activation.Arguments().ok()?.to_string().as_str() {
        "done" => Some(Response::Done),
        "snooze" => Some(Response::Postpone(SNOOZE_MINUTES)),
        "delay" => chosen_delay(&activation).map(Response::Postpone),
        _ => None,
    }
}

/// Minutes chosen in the list of delays.
fn chosen_delay(activation: &ToastActivatedEventArgs) -> Option<i64> {
    let inputs: ValueSet = activation.UserInput().ok()?;
    let chosen: IReference<HSTRING> = inputs.Lookup(&HSTRING::from("delay")).ok()?.cast().ok()?;
    chosen.Value().ok()?.to_string().parse().ok()
}
