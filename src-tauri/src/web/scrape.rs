use std::collections::BTreeMap;

use scraper::{Html, Selector};
use url::Url;

use crate::config::WebConfig;
use crate::web::{search::normalize_query_url, Link, PageData};

pub async fn fetch_page(
    http: &reqwest::Client,
    cfg: &WebConfig,
    url: &str,
) -> anyhow::Result<PageData> {
    let parsed = Url::parse(url)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        anyhow::bail!("only http(s) URLs can be fetched");
    }

    let resp = http.get(parsed.clone()).send().await?;
    let status = resp.status();
    let final_url = resp.url().to_string();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    let bytes = resp.bytes().await?;
    let truncated = bytes.len() > cfg.max_bytes;
    let slice = &bytes[..bytes.len().min(cfg.max_bytes)];

    if !content_type.contains("html") && !content_type.is_empty() {
        let text = decode_body(slice, &content_type);
        return Ok(PageData {
            url: url.to_string(),
            final_url,
            status: status.as_u16(),
            title: String::new(),
            markdown: text.clone(),
            text,
            links: Vec::new(),
            tables: Vec::new(),
            meta: BTreeMap::new(),
            truncated,
        });
    }

    if !status.is_success() {
        anyhow::bail!("page returned HTTP {status}");
    }

    let html = decode_body(slice, &content_type);
    Ok(extract(&html, &parsed, &final_url, status.as_u16(), truncated))
}

/// Decode a response body using the charset from Content-Type (many pages are
/// not UTF-8), falling back to lossy UTF-8.
pub fn decode_body(bytes: &[u8], content_type: &str) -> String {
    let charset = content_type
        .split("charset=")
        .nth(1)
        .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string());
    match charset.as_deref() {
        Some(label) if !label.eq_ignore_ascii_case("utf-8") => {
            let enc = encoding_rs::Encoding::for_label(label.as_bytes())
                .unwrap_or(encoding_rs::UTF_8);
            let (text, _, _) = enc.decode(bytes);
            text.to_string()
        }
        _ => String::from_utf8_lossy(bytes).to_string(),
    }
}

pub fn extract(
    html: &str,
    base: &Url,
    final_url: &str,
    status: u16,
    truncated: bool,
) -> PageData {
    let doc = Html::parse_document(html);

    let title = doc
        .select(&sel("title"))
        .next()
        .map(|e| e.text().collect::<String>().trim().to_string())
        .unwrap_or_default();

    let mut meta = BTreeMap::new();
    for el in doc.select(&sel("meta")) {
        let name = el
            .value()
            .attr("name")
            .or_else(|| el.value().attr("property"))
            .unwrap_or("");
        let content = el.value().attr("content").unwrap_or("");
        if !name.is_empty() && !content.is_empty() {
            meta.insert(name.to_string(), content.to_string());
        }
    }

    let mut links = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for el in doc.select(&sel("a[href]")) {
        let href = el.value().attr("href").unwrap_or("");
        let text = el.text().collect::<String>().trim().to_string();
        if let Some(abs) = normalize_query_url(base, href) {
            if seen.insert(abs.clone()) {
                links.push(Link { text, href: abs });
            }
        }
        if links.len() >= 200 {
            break;
        }
    }

    let mut tables = Vec::new();
    for table in doc.select(&sel("table")) {
        let mut rows = Vec::new();
        for row in table.select(&sel("tr")) {
            let cells: Vec<String> = row
                .select(&sel("th, td"))
                .map(|c| normalize_ws(&c.text().collect::<String>()))
                .collect();
            if !cells.is_empty() {
                rows.push(cells);
            }
        }
        if !rows.is_empty() {
            tables.push(rows);
        }
        if tables.len() >= 10 {
            break;
        }
    }

    let markdown = html_to_markdown(&doc);
    let text = visible_text(&doc);

    PageData {
        url: base.to_string(),
        final_url: final_url.to_string(),
        status,
        title,
        text,
        markdown,
        links,
        tables,
        meta,
        truncated,
    }
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("static selector is valid")
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Visible text only: skips script/style/head content that would otherwise
/// pollute the extracted text.
fn visible_text(doc: &Html) -> String {
    fn walk(el: scraper::ElementRef, out: &mut String) {
        if matches!(
            el.value().name(),
            "script" | "style" | "noscript" | "svg" | "head" | "template"
        ) {
            return;
        }
        for child in el.children() {
            match child.value() {
                scraper::Node::Text(t) => {
                    out.push_str(t);
                    out.push('\n');
                }
                scraper::Node::Element(_) => {
                    if let Some(child_el) = scraper::ElementRef::wrap(child) {
                        walk(child_el, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = String::new();
    walk(doc.root_element(), &mut out);
    normalize_ws_keep_lines(&out)
}

fn normalize_ws_keep_lines(s: &str) -> String {    let mut out = Vec::new();
    for line in s.lines() {
        let l = normalize_ws(line);
        if !l.is_empty() {
            out.push(l);
        }
    }
    out.join("\n")
}

/// Walk the DOM producing markdown-ish output: headings, paragraphs, lists, links, code.
pub fn html_to_markdown(doc: &Html) -> String {
    let mut out = String::new();
    let skip = ["script", "style", "noscript", "svg", "head", "template"];
    walk(doc.root_element(), &mut out, &skip);
    normalize_md(&out)
}

fn walk(el: scraper::ElementRef, out: &mut String, skip: &[&str]) {
    let name = el.value().name();
    if skip.contains(&name) {
        return;
    }
    match name {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = name[1..].parse::<usize>().unwrap_or(1);
            out.push_str("\n\n");
            out.push_str(&"#".repeat(level));
            out.push(' ');
            out.push_str(&normalize_ws(&el.text().collect::<String>()));
            out.push_str("\n\n");
            return;
        }
        "p" | "div" | "section" | "article" | "header" | "footer" | "main" => {
            out.push('\n');
        }
        "br" => {
            out.push('\n');
            return;
        }
        "li" => out.push_str("\n- "),
        "pre" | "code" => {
            out.push_str("\n```\n");
            out.push_str(&el.text().collect::<String>());
            out.push_str("\n```\n");
            return;
        }
        "a" => {
            let href = el.value().attr("href").unwrap_or("");
            let text = normalize_ws(&el.text().collect::<String>());
            if !text.is_empty() {
                if href.is_empty() {
                    out.push_str(&text);
                } else {
                    out.push_str(&format!("[{text}]({href})"));
                }
                out.push(' ');
            }
            return;
        }
        "blockquote" => {
            out.push_str("\n> ");
        }
        _ => {}
    }

    for child in el.children() {
        match child.value() {
            scraper::Node::Text(t) => {
                let text = t.trim();
                if !text.is_empty() {
                    out.push_str(text);
                    out.push(' ');
                }
            }
            scraper::Node::Element(_) => {
                if let Some(child_el) = scraper::ElementRef::wrap(child) {
                    walk(child_el, out, skip);
                }
            }
            _ => {}
        }
    }

    if matches!(
        name,
        "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "blockquote"
    ) {
        out.push('\n');
    }
}

fn normalize_md(s: &str) -> String {
    let mut out = Vec::new();
    let mut blank_run = 0;
    for line in s.lines() {
        let l = line.trim_end().to_string();
        if l.trim().is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
            out.push(String::new());
        } else {
            blank_run = 0;
            out.push(l);
        }
    }
    out.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_structure() {
        let html = r#"<html><head><title>T</title><meta name="description" content="d"></head>
        <body><h1>Head</h1><p>Hello <a href="/x">link</a> world.</p>
        <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>
        <script>bad()</script></body></html>"#;
        let base = Url::parse("https://example.com").unwrap();
        let page = extract(html, &base, "https://example.com/", 200, false);
        assert_eq!(page.title, "T");
        assert_eq!(page.meta.get("description").map(String::as_str), Some("d"));
        assert!(page.markdown.contains("# Head"));
        assert!(page.markdown.contains("Hello"));
        assert!(!page.markdown.contains("bad()"));
        assert_eq!(page.links.len(), 1);
        assert_eq!(page.links[0].href, "https://example.com/x");
        assert_eq!(page.tables.len(), 1);
        assert_eq!(page.tables[0][1], vec!["1", "2"]);
    }

    #[test]
    fn decodes_non_utf8_bodies() {
        // "café" in windows-1252: caf\xe9
        let bytes = [b'c', b'a', b'f', 0xE9];
        assert_eq!(decode_body(&bytes, "text/html; charset=windows-1252"), "café");
        assert_eq!(decode_body(b"caf\xc3\xa9", "text/html; charset=utf-8"), "café");
        assert_eq!(decode_body(b"caf\xc3\xa9", ""), "café");
    }

    #[test]
    fn text_excludes_scripts() {
        let html = "<html><body><p>Visible</p><script>hidden()</script><style>.x{}</style></body></html>";
        let base = Url::parse("https://example.com").unwrap();
        let page = extract(html, &base, "https://example.com/", 200, false);
        assert!(page.text.contains("Visible"));
        assert!(!page.text.contains("hidden"));
        assert!(!page.text.contains(".x"));
    }
}
