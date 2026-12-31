//! Web search through the HTML interface of DuckDuckGo, which needs no API key, and
//! reading of the pages that are found.

use std::net::IpAddr;
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::{Attempt, Policy};
use reqwest::{Client, Response, Url};

/// Page that returns results as plain HTML.
const SEARCH_ENDPOINT: &str = "https://html.duckduckgo.com/html/";

/// Name sent with each request.
const USER_AGENT: &str = concat!("Koi/", env!("CARGO_PKG_VERSION"));

/// Longest time a search may take.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(15);

/// Most results returned to the model.
const MAX_RESULTS: usize = 6;

/// Longest time that reading a page may take.
const PAGE_TIMEOUT: Duration = Duration::from_secs(20);

/// Most bytes downloaded from a page.
const MAX_PAGE_BYTES: usize = 2_000_000;

/// Most bytes downloaded from a page that a passage is copied from, which holds a book.
const MAX_BOOK_BYTES: usize = 8_000_000;

/// Named entities of punctuation and of Spanish letters, with what they stand for.
const ENTITIES: [(&str, &str); 15] = [
    ("&rsquo;", "’"),
    ("&lsquo;", "‘"),
    ("&rdquo;", "”"),
    ("&ldquo;", "“"),
    ("&mdash;", "—"),
    ("&ndash;", "–"),
    ("&hellip;", "…"),
    ("&aacute;", "á"),
    ("&eacute;", "é"),
    ("&iacute;", "í"),
    ("&oacute;", "ó"),
    ("&uacute;", "ú"),
    ("&ntilde;", "ñ"),
    ("&iquest;", "¿"),
    ("&iexcl;", "¡"),
];

/// Most redirects followed to reach a page.
const MAX_REDIRECTS: usize = 5;

/// Elements whose content is not part of what a page says.
const HIDDEN_ELEMENTS: [&str; 6] = ["head", "script", "style", "noscript", "svg", "template"];

/// Elements that start a new line of text.
const BLOCK_ELEMENTS: [&str; 16] = [
    "p", "div", "br", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "section", "article",
    "header", "footer",
];

/// One search result.
struct SearchResult {
    title: String,
    url: String,
    snippet: String,
}

/// Searches the web and returns the titles, addresses and snippets of the best results.
pub async fn search(query: &str) -> Result<String, String> {
    let network = |error: reqwest::Error| -> String { format!("search failed: {error}") };
    let url: Url = Url::parse_with_params(SEARCH_ENDPOINT, [("q", query)])
        .map_err(|error| error.to_string())?;
    let client: Client = Client::builder()
        .user_agent(USER_AGENT)
        .timeout(SEARCH_TIMEOUT)
        .build()
        .map_err(network)?;
    let page: String = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(network)?
        .text()
        .await
        .map_err(network)?;

    let results: Vec<SearchResult> = parse_results(&page);
    if results.is_empty() {
        return Err("the search page returned no readable results".to_string());
    }
    let blocks: Vec<String> = results
        .iter()
        .map(|result: &SearchResult| {
            format!("{}\n{}\n{}", result.title, result.url, result.snippet)
        })
        .collect();
    Ok(blocks.join("\n\n"))
}

/// Downloads a public web page and returns its text without markup.
pub async fn read(address: &str) -> Result<String, String> {
    read_up_to(address, MAX_PAGE_BYTES).await
}

/// Like `read`, but for pages long enough to hold a whole book.
pub async fn read_book(address: &str) -> Result<String, String> {
    read_up_to(address, MAX_BOOK_BYTES).await
}

/// The text of a public web page, reading no further than about `limit` bytes of it.
async fn read_up_to(address: &str, limit: usize) -> Result<String, String> {
    let network = |error: reqwest::Error| -> String { format!("could not read the page: {error}") };
    let url: Url = public_address(address)?;
    let redirects: Policy = Policy::custom(|attempt: Attempt<'_>| {
        if attempt.previous().len() < MAX_REDIRECTS && is_public(attempt.url()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    let client: Client = Client::builder()
        .user_agent(USER_AGENT)
        .timeout(PAGE_TIMEOUT)
        .redirect(redirects)
        .build()
        .map_err(network)?;
    let mut response: Response = client
        .get(url)
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(network)?;

    let kind: String = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let readable: bool = kind.is_empty()
        || kind.starts_with("text/")
        || kind.contains("json")
        || kind.contains("xml");
    if !readable {
        return Err(format!("the address holds no text but {kind}"));
    }

    let mut bytes: Vec<u8> = Vec::new();
    while bytes.len() < limit {
        let Some(chunk) = response.chunk().await.map_err(network)? else {
            break;
        };
        bytes.extend_from_slice(&chunk);
    }
    let body: String = String::from_utf8_lossy(&bytes).into_owned();
    let text: String = if kind.is_empty() || kind.contains("html") {
        page_text(&body)
    } else {
        body
    };
    if text.trim().is_empty() {
        return Err("the page has no readable text".to_string());
    }
    Ok(text)
}

/// Parses the address of a page, taking it as secure when it names no scheme, and rejects
/// those that point at this computer or its local network.
pub fn public_address(address: &str) -> Result<Url, String> {
    let address: &str = address.trim();
    let complete: String = if address.contains("://") {
        address.to_string()
    } else {
        format!("https://{address}")
    };
    let url: Url =
        Url::parse(&complete).map_err(|error| format!("'{address}' is not an address: {error}"))?;
    if is_public(&url) {
        Ok(url)
    } else {
        Err(format!("{address} is not a public web page"))
    }
}

/// Whether the address is a web address whose host is not local or private by its name.
fn is_public(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host: &str = host.trim_matches(['[', ']']).trim_end_matches('.');
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            !(ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified())
        }
        Ok(IpAddr::V6(ip)) => {
            !(ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
                || ip.to_ipv4_mapped().is_some())
        }
        Err(_) => host.contains('.') && !host.ends_with(".localhost") && !host.ends_with(".local"),
    }
}

/// Adds text between two tags, where the ends of lines are only spaces unless preformatted.
fn push_text(kept: &mut String, text: &str, preformatted: bool) {
    if preformatted {
        kept.push_str(text);
    } else {
        kept.push_str(&text.replace(['\r', '\n'], " "));
    }
}

/// The text of a page, one block to a line.
fn page_text(html: &str) -> String {
    let lowercase: String = html.to_ascii_lowercase();
    let mut kept: String = String::new();
    let mut position: usize = 0;
    let mut preformatted: bool = false;
    while let Some(found) = lowercase[position..].find('<') {
        let start: usize = position + found;
        push_text(&mut kept, &html[position..start], preformatted);
        let name: String = lowercase[start + 1..]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if name == "pre" {
            preformatted = !lowercase[start..].starts_with("</");
        }
        let closing: String = format!("</{name}");
        let hidden: bool =
            HIDDEN_ELEMENTS.contains(&name.as_str()) && !lowercase[start..].starts_with("</");
        let search_from: usize = if hidden {
            lowercase[start..]
                .find(&closing)
                .map_or(html.len(), |end: usize| start + end)
        } else {
            start
        };
        position = lowercase[search_from..]
            .find('>')
            .map_or(html.len(), |end: usize| search_from + end + 1);
        kept.push(if BLOCK_ELEMENTS.contains(&name.as_str()) {
            '\n'
        } else {
            ' '
        });
    }
    push_text(&mut kept, &html[position..], preformatted);
    kept.lines()
        .map(plain_text)
        .filter(|line: &String| !line.is_empty())
        .collect::<Vec<String>>()
        .join("\n")
}

/// Extracts the results from the page, skipping advertisements.
fn parse_results(page: &str) -> Vec<SearchResult> {
    page.split("class=\"result__a\"")
        .skip(1)
        .filter_map(parse_result)
        .take(MAX_RESULTS)
        .collect()
}

/// Reads one result from the text that follows its title class.
fn parse_result(block: &str) -> Option<SearchResult> {
    let link: &str = block.split_once("href=\"")?.1.split_once('"')?.0;
    if link.contains("duckduckgo.com/y.js") {
        return None;
    }
    let title: &str = block.split_once('>')?.1.split_once("</a>")?.0;
    let snippet: &str = block
        .split_once("class=\"result__snippet\"")
        .and_then(|(_, rest): (&str, &str)| rest.split_once('>'))
        .and_then(|(_, rest): (&str, &str)| rest.split_once("</a>"))
        .map_or("", |(text, _): (&str, &str)| text);
    Some(SearchResult {
        title: plain_text(title),
        url: target_address(&plain_text(link)),
        snippet: plain_text(snippet),
    })
}

/// Returns the destination of a DuckDuckGo redirect, or the link itself.
fn target_address(link: &str) -> String {
    let absolute: String = if link.starts_with("//") {
        format!("https:{link}")
    } else {
        link.to_string()
    };
    Url::parse(&absolute)
        .ok()
        .and_then(|url: Url| {
            url.query_pairs()
                .find(|(key, _)| key == "uddg")
                .map(|(_, value)| value.into_owned())
        })
        .unwrap_or(absolute)
}

/// Removes tags, decodes the common entities and collapses white space.
pub(crate) fn plain_text(html: &str) -> String {
    let mut text: String = String::new();
    let mut in_tag: bool = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    let named: String = ENTITIES
        .iter()
        .fold(text, |text: String, (entity, character): &(&str, &str)| {
            text.replace(entity, character)
        });
    let decoded: String = named
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    decoded.split_whitespace().collect::<Vec<&str>>().join(" ")
}
