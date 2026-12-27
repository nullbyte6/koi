//! Web search through the HTML interface of DuckDuckGo, which needs no API key.

use std::time::Duration;

use reqwest::{Client, Url};

/// Page that returns results as plain HTML.
const SEARCH_ENDPOINT: &str = "https://html.duckduckgo.com/html/";

/// Name sent with each request.
const USER_AGENT: &str = concat!("Rumbo/", env!("CARGO_PKG_VERSION"));

/// Longest time a search may take.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(15);

/// Most results returned to the model.
const MAX_RESULTS: usize = 6;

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
fn plain_text(html: &str) -> String {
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
    let decoded: String = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    decoded.split_whitespace().collect::<Vec<&str>>().join(" ")
}
