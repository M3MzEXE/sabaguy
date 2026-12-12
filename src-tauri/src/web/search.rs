use scraper::{Html, Selector};
use serde_json::Value;
use url::Url;

use crate::config::{SearchProvider, WebConfig};
use crate::web::SearchResult;

pub async fn search(
    http: &reqwest::Client,
    cfg: &WebConfig,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<SearchResult>> {
    match cfg.search_provider {
        SearchProvider::Builtin => builtin(http, query, count).await,
        SearchProvider::Searxng => searxng(http, cfg, query, count).await,
        SearchProvider::Brave => brave(http, cfg, query, count).await,
        SearchProvider::Tavily => tavily(http, cfg, query, count).await,
    }
}

/// Built-in search: queries DuckDuckGo and extracts results.
/// No external server or API key needed. Tries the lite endpoint first,
/// then the classic HTML endpoint.
async fn builtin(
    http: &reqwest::Client,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<SearchResult>> {
    let mut last_error = String::new();
    for (url, block_sel, link_sel, snippet_sel) in [
        ("https://lite.duckduckgo.com/lite/", "a.result-link", "a.result-link", ".result-snippet"),
        ("https://html.duckduckgo.com/html/", ".result", "a.result__a", ".result__snippet"),
    ] {
        let resp = match http
            .get(url)
            .query(&[("q", query)])
            .header("Accept", "text/html")
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(e) => {
                last_error = format!("request to {url} failed: {e}");
                continue;
            }
        };
        if !resp.status().is_success() {
            last_error = format!("{url} returned HTTP {}", resp.status());
            continue;
        }
        let html = resp.text().await.unwrap_or_default();
        let doc = Html::parse_document(&html);
        let block = Selector::parse(block_sel).expect("selector");
        let link = Selector::parse(link_sel).expect("selector");
        let snippet = Selector::parse(snippet_sel).expect("selector");

        let mut out = Vec::new();
        for item in doc.select(&block) {
            let a = if item.value().name() == "a" {
                item
            } else {
                match item.select(&link).next() {
                    Some(a) => a,
                    None => continue,
                }
            };
            let href = a.value().attr("href").unwrap_or("");
            let Some(url) = decode_ddg_href(href) else { continue };
            let title = a.text().collect::<String>().trim().to_string();
            if title.is_empty() || url.contains("duckduckgo.com") {
                continue;
            }
            // On the lite layout the snippet follows the link in the same table.
            let snippet_text = doc
                .select(&snippet)
                .nth(out.len())
                .map(|s| s.text().collect::<String>().trim().to_string())
                .unwrap_or_default();
            out.push(SearchResult { title, url, snippet: snippet_text });
            if out.len() >= count {
                break;
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
        last_error = format!("{url} returned a page with no parsable results");
    }
    anyhow::bail!(
        "web search returned no results ({last_error}). DuckDuckGo may be blocking this request; \
         set a SearXNG URL or a Brave/Tavily key in Settings -> Web."
    )
}

/// DuckDuckGo wraps results as `//duckduckgo.com/l/?uddg=<encoded url>`.
pub fn decode_ddg_href(href: &str) -> Option<String> {
    let absolute = if href.starts_with("//") {
        format!("https:{href}")
    } else {
        href.to_string()
    };
    let url = Url::parse(&absolute).ok()?;
    for (key, value) in url.query_pairs() {
        if key == "uddg" {
            return Some(value.into_owned());
        }
    }
    match url.scheme() {
        "http" | "https" => Some(url.to_string()),
        _ => None,
    }
}

async fn searxng(
    http: &reqwest::Client,
    cfg: &WebConfig,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<SearchResult>> {
    let base = cfg.searxng_url.trim_end_matches('/');
    let url = format!("{base}/search");
    let resp = http
        .get(&url)
        .query(&[("q", query), ("format", "json")])
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "SearXNG returned {}. Ensure it is running at {} with the JSON format enabled.",
            resp.status(),
            base
        );
    }
    let v: Value = resp.json().await?;
    let mut out = Vec::new();
    if let Some(items) = v["results"].as_array() {
        for item in items.iter().take(count) {
            let url = item["url"].as_str().unwrap_or_default();
            if url.is_empty() {
                continue;
            }
            out.push(SearchResult {
                title: item["title"].as_str().unwrap_or_default().to_string(),
                url: url.to_string(),
                snippet: item["content"].as_str().unwrap_or_default().to_string(),
            });
        }
    }
    Ok(out)
}

async fn brave(
    http: &reqwest::Client,
    cfg: &WebConfig,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<SearchResult>> {
    if cfg.brave_api_key.is_empty() {
        anyhow::bail!("Brave search selected but web.brave_api_key is empty");
    }
    let resp = http
        .get("https://api.search.brave.com/res/v1/web/search")
        .header("Accept", "application/json")
        .header("X-Subscription-Token", &cfg.brave_api_key)
        .query(&[("q", query), ("count", &count.to_string())])
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!("Brave returned {}", resp.status());
    }
    let v: Value = resp.json().await?;
    let mut out = Vec::new();
    if let Some(items) = v["web"]["results"].as_array() {
        for item in items.iter().take(count) {
            out.push(SearchResult {
                title: item["title"].as_str().unwrap_or_default().to_string(),
                url: item["url"].as_str().unwrap_or_default().to_string(),
                snippet: item["description"].as_str().unwrap_or_default().to_string(),
            });
        }
    }
    Ok(out)
}

async fn tavily(
    http: &reqwest::Client,
    cfg: &WebConfig,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<SearchResult>> {
    if cfg.tavily_api_key.is_empty() {
        anyhow::bail!("Tavily search selected but web.tavily_api_key is empty");
    }
    let body = serde_json::json!({
        "api_key": cfg.tavily_api_key,
        "query": query,
        "max_results": count,
    });
    let resp = http
        .post("https://api.tavily.com/search")
        .json(&body)
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!("Tavily returned {}", resp.status());
    }
    let v: Value = resp.json().await?;
    let mut out = Vec::new();
    if let Some(items) = v["results"].as_array() {
        for item in items.iter().take(count) {
            out.push(SearchResult {
                title: item["title"].as_str().unwrap_or_default().to_string(),
                url: item["url"].as_str().unwrap_or_default().to_string(),
                snippet: item["content"].as_str().unwrap_or_default().to_string(),
            });
        }
    }
    Ok(out)
}

pub fn normalize_query_url(base: &Url, href: &str) -> Option<String> {
    let parsed = base.join(href).ok()?;
    match parsed.scheme() {
        "http" | "https" => Some(parsed.to_string()),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_duckduckgo_redirect() {
        let href = "//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fpage%3Fa%3D1&rut=x";
        assert_eq!(decode_ddg_href(href).as_deref(), Some("https://example.com/page?a=1"));
    }

    #[test]
    fn keeps_direct_links_and_drops_junk() {
        assert_eq!(decode_ddg_href("https://example.org/x").as_deref(), Some("https://example.org/x"));
        assert!(decode_ddg_href("javascript:alert(1)").is_none());
        assert!(decode_ddg_href("").is_none());
    }
}
