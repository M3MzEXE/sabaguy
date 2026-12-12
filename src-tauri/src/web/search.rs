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

/// Built-in search: queries DuckDuckGo's HTML endpoint and extracts results.
/// No external server or API key needed.
async fn builtin(
    http: &reqwest::Client,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<SearchResult>> {
    let resp = http
        .get("https://html.duckduckgo.com/html/")
        .query(&[("q", query)])
        .header("Accept", "text/html")
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "built-in search returned {}; try a SearXNG URL or an API provider in Settings -> Web",
            resp.status()
        );
    }
    let html = resp.text().await?;
    let doc = Html::parse_document(&html);
    let block = Selector::parse(".result").expect("selector");
    let link = Selector::parse("a.result__a").expect("selector");
    let snippet = Selector::parse(".result__snippet").expect("selector");

    let mut out = Vec::new();
    for item in doc.select(&block) {
        let Some(a) = item.select(&link).next() else { continue };
        let href = a.value().attr("href").unwrap_or("");
        let Some(url) = decode_ddg_href(href) else { continue };
        out.push(SearchResult {
            title: a.text().collect::<String>().trim().to_string(),
            url,
            snippet: item
                .select(&snippet)
                .next()
                .map(|s| s.text().collect::<String>().trim().to_string())
                .unwrap_or_default(),
        });
        if out.len() >= count {
            break;
        }
    }
    Ok(out)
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
