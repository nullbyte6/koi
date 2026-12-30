//! Account of Spotify: signs the user in with the authorization code flow with PKCE, which
//! needs no client secret, and keeps the session in the Credential Manager of Windows.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use windows::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};
use windows::Win32::Security::Cryptography::{
    BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Port of this computer where Spotify sends the browser back after the sign in.
const CALLBACK_PORT: u16 = 8888;

/// Address that the app of the user must list in the dashboard of Spotify.
pub const REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";

/// Page where the user allows Koi to use the account.
const AUTHORIZE_PAGE: &str = "https://accounts.spotify.com/authorize";

/// Address that hands out the tokens.
const TOKEN_ENDPOINT: &str = "https://accounts.spotify.com/api/token";

/// What Koi asks to do with the account: see its devices and control what plays.
const SCOPES: &str = "user-read-playback-state user-modify-playback-state";

/// Name of the entry of the Credential Manager that holds the session.
const CREDENTIAL_NAME: &str = "Koi/Spotify";

/// Longest wait for the user to sign in on the browser.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Longest time a request to Spotify may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Random bytes of the secrets of one sign in, which encode to 43 characters.
const SECRET_BYTES: usize = 32;

/// What is needed to get new access tokens.
#[derive(Serialize, Deserialize)]
struct Session {
    client_id: String,
    refresh_token: String,
}

/// Answer of the token address.
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
}

/// Whether an account is connected.
pub fn is_connected() -> bool {
    read_session().is_some()
}

/// Forgets the connected account.
pub fn disconnect() -> Result<(), String> {
    if !is_connected() {
        return Ok(());
    }
    unsafe { CredDeleteW(&HSTRING::from(CREDENTIAL_NAME), CRED_TYPE_GENERIC, None) }
        .map_err(|error: windows::core::Error| error.to_string())
}

/// Signs in the user: `open_browser` shows the page of Spotify and this waits for the
/// browser to come back with the permission.
pub async fn connect(
    client_id: &str,
    open_browser: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    let client_id: &str = client_id.trim();
    if client_id.is_empty()
        || !client_id
            .bytes()
            .all(|byte: u8| byte.is_ascii_alphanumeric())
    {
        return Err("that is not a Client ID".to_string());
    }
    let listener: TcpListener = TcpListener::bind(("127.0.0.1", CALLBACK_PORT))
        .await
        .map_err(|error: std::io::Error| format!("port {CALLBACK_PORT} is not free: {error}"))?;
    let verifier: String = random_secret()?;
    let state: String = random_secret()?;
    let page: Url = Url::parse_with_params(
        AUTHORIZE_PAGE,
        [
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", REDIRECT_URI),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge(&verifier)?),
            ("state", &state),
            ("scope", SCOPES),
        ],
    )
    .map_err(|error| error.to_string())?;
    open_browser(page.as_str())?;
    let code: String = tokio::time::timeout(SIGN_IN_TIMEOUT, wait_for_code(&listener, &state))
        .await
        .map_err(|_| "the sign in took too long".to_string())??;
    let tokens: Tokens = request_tokens(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", REDIRECT_URI),
        ("client_id", client_id),
        ("code_verifier", &verifier),
    ])
    .await?;
    let refresh_token: String = tokens
        .refresh_token
        .ok_or("Spotify gave no lasting session")?;
    write_session(&Session {
        client_id: client_id.to_string(),
        refresh_token,
    })
}

/// A token to use the account now, keeping the new session if Spotify replaces it.
pub(crate) async fn access_token() -> Result<String, String> {
    let session: Session = read_session().ok_or(
        "Spotify is not connected: tell the user to connect it in the settings, under Spotify",
    )?;
    let tokens: Tokens = request_tokens(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &session.refresh_token),
        ("client_id", &session.client_id),
    ])
    .await?;
    if let Some(refresh_token) = tokens.refresh_token {
        write_session(&Session {
            client_id: session.client_id,
            refresh_token,
        })?;
    }
    Ok(tokens.access_token)
}

/// A client for the requests to Spotify.
pub(crate) fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|error: reqwest::Error| error.to_string())
}

/// Asks the token address, forgetting a session that Spotify no longer admits.
async fn request_tokens(fields: &[(&str, &str)]) -> Result<Tokens, String> {
    let network = |error: reqwest::Error| -> String { format!("could not reach Spotify: {error}") };
    let form: Url =
        Url::parse_with_params(TOKEN_ENDPOINT, fields).map_err(|error| error.to_string())?;
    let response: Response = client()?
        .post(TOKEN_ENDPOINT)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form.query().unwrap_or_default().to_string())
        .send()
        .await
        .map_err(network)?;
    let status: StatusCode = response.status();
    let body: String = response.text().await.map_err(network)?;
    if body.contains("invalid_grant") {
        disconnect()?;
        return Err("the session of Spotify ended: tell the user to connect it again".to_string());
    }
    if !status.is_success() {
        return Err(format!("Spotify refused the sign in ({status})"));
    }
    serde_json::from_str(&body).map_err(|error: serde_json::Error| error.to_string())
}

/// Answers the requests of the browser until one brings the code of this sign in.
async fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String, String> {
    let network = |error: std::io::Error| -> String { error.to_string() };
    loop {
        let (mut stream, _): (TcpStream, _) = listener.accept().await.map_err(network)?;
        let mut buffer: [u8; 4096] = [0; 4096];
        let length: usize = stream.read(&mut buffer).await.map_err(network)?;
        let request: String = String::from_utf8_lossy(&buffer[..length]).into_owned();
        let outcome: Option<Result<String, String>> = callback_outcome(&request, state);
        let message: &str = match outcome {
            Some(Ok(_)) => "Koi is connecting to Spotify. You can close this tab.",
            Some(Err(_)) => "Koi was not connected to Spotify. You can close this tab.",
            None => "",
        };
        let reply: String = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{message}",
            message.len()
        );
        let _: std::io::Result<()> = stream.write_all(reply.as_bytes()).await;
        if let Some(outcome) = outcome {
            return outcome;
        }
    }
}

/// The code or the refusal that a request brings, if it belongs to this sign in.
fn callback_outcome(request: &str, state: &str) -> Option<Result<String, String>> {
    let target: &str = request.split_whitespace().nth(1)?;
    let url: Url = Url::parse(REDIRECT_URI).ok()?.join(target).ok()?;
    let value = |name: &str| -> Option<String> {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/callback" || value("state").as_deref() != Some(state) {
        return None;
    }
    Some(value("code").ok_or_else(|| "the permission was not given".to_string()))
}

/// An unpredictable text that is safe inside an address.
fn random_secret() -> Result<String, String> {
    let mut bytes: [u8; SECRET_BYTES] = [0; SECRET_BYTES];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|error: windows::core::Error| error.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The SHA-256 of the verifier, as PKCE sends it.
fn challenge(verifier: &str) -> Result<String, String> {
    let mut hash: [u8; 32] = [0; 32];
    unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            None,
            verifier.as_bytes(),
            &mut hash,
        )
    }
    .ok()
    .map_err(|error: windows::core::Error| error.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(hash))
}

/// The session kept by Windows, if there is one.
fn read_session() -> Option<Session> {
    let mut found: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        CredReadW(
            &HSTRING::from(CREDENTIAL_NAME),
            CRED_TYPE_GENERIC,
            None,
            &mut found,
        )
    }
    .ok()?;
    let session: Option<Session> = unsafe {
        let blob: &[u8] = std::slice::from_raw_parts(
            (*found).CredentialBlob,
            (*found).CredentialBlobSize as usize,
        );
        serde_json::from_slice(blob).ok()
    };
    unsafe { CredFree(found.cast()) };
    session
}

/// Keeps the session, encrypted by Windows for this user.
fn write_session(session: &Session) -> Result<(), String> {
    let mut blob: Vec<u8> =
        serde_json::to_vec(session).map_err(|error: serde_json::Error| error.to_string())?;
    let name: HSTRING = HSTRING::from(CREDENTIAL_NAME);
    let credential: CREDENTIALW = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(PCWSTR(name.as_ptr()).0.cast_mut()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&credential, 0) }.map_err(|error: windows::core::Error| error.to_string())
}
