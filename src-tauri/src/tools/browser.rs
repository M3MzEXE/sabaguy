//! Built-in browser on Chrome/Edge via headless_chrome.
//!
//! Runs headless by default; the user can switch to a visible window and take
//! control (CAPTCHAs, unsticking the agent). One shared tab per app session.

use std::path::PathBuf;
use std::sync::Arc;

use headless_chrome::browser::tab::Tab;
use headless_chrome::{Browser, LaunchOptions};
use parking_lot::Mutex;

struct Session {
    _browser: Browser,
    tab: Arc<Tab>,
}

pub struct BrowserState {
    inner: Mutex<Option<Session>>,
    /// Show the browser window so the user can take over.
    headed: Mutex<bool>,
    last_used: Mutex<std::time::Instant>,
}

/// Close the browser after this long without use.
const IDLE_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(600);

/// Find a Chromium-based browser. Edge ships with Windows, so it is the
/// reliable fallback when Chrome is absent.
pub fn find_browser_executable() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local);
        for rel in [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe"] {
            let p = base.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

impl BrowserState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            headed: Mutex::new(false),
            last_used: Mutex::new(std::time::Instant::now()),
        }
    }

    pub fn is_headed(&self) -> bool {
        *self.headed.lock()
    }

    pub fn has_session(&self) -> bool {
        self.inner.lock().is_some()
    }

    pub fn set_headed(&self, headed: bool) {
        *self.headed.lock() = headed;
        // Relaunch on next use so the new mode applies.
        *self.inner.lock() = None;
    }

    /// Run an action against the shared tab. A crashed or closed browser leaves
    /// a dead CDP connection, so one automatic relaunch is attempted.
    fn with_tab<T>(&self, f: impl Fn(&Tab) -> anyhow::Result<T>) -> anyhow::Result<T> {
        if self.has_session() && self.last_used.lock().elapsed() > IDLE_SHUTDOWN {
            *self.inner.lock() = None;
        }
        let result = match self.with_tab_once(&f) {
            Ok(value) => Ok(value),
            Err(first) => {
                *self.inner.lock() = None;
                self.with_tab_once(&f)
                    .map_err(|second| anyhow::anyhow!("{first} (after relaunch: {second})"))
            }
        };
        if result.is_ok() {
            *self.last_used.lock() = std::time::Instant::now();
        }
        result
    }

    fn with_tab_once<T>(&self, f: &impl Fn(&Tab) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let mut guard = self.inner.lock();
        if guard.is_none() {
            let headed = *self.headed.lock();
            let mut builder = LaunchOptions::default_builder();
            builder.headless(!headed);
            builder.window_size(Some((1280, 860)));
            if let Some(path) = find_browser_executable() {
                builder.path(Some(path));
            }
            let options = builder
                .build()
                .map_err(|e| anyhow::anyhow!("browser launch options failed: {e}"))?;
            let browser = Browser::new(options).map_err(|e| {
                anyhow::anyhow!("could not launch a browser (install Chrome or Edge): {e}")
            })?;
            let tab = browser
                .new_tab()
                .map_err(|e| anyhow::anyhow!("could not open a browser tab: {e}"))?;
            *guard = Some(Session { _browser: browser, tab });
        }
        let session = guard.as_ref().expect("session exists");
        let _ = session
            .tab
            .set_default_timeout(std::time::Duration::from_secs(30));
        f(&session.tab)
    }

    /// Navigate and return (title, markdown, final url).
    pub fn open(&self, url: &str) -> anyhow::Result<(String, String, String)> {
        self.with_tab(|tab| {
            tab.navigate_to(url)
                .map_err(|e| anyhow::anyhow!("navigation failed: {e}"))?
                .wait_until_navigated()
                .map_err(|e| anyhow::anyhow!("navigation failed: {e}"))?;
            ok_page(tab)
        })
    }

    pub fn click(&self, selector: &str) -> anyhow::Result<(String, String, String)> {
        self.with_tab(|tab| {
            let element = tab
                .find_element(selector)
                .map_err(|e| anyhow::anyhow!("selector '{selector}' not found: {e}"))?;
            element
                .click()
                .map_err(|e| anyhow::anyhow!("click failed: {e}"))?;
            std::thread::sleep(std::time::Duration::from_millis(600));
            ok_page(tab)
        })
    }

    pub fn type_text(&self, selector: &str, text: &str) -> anyhow::Result<String> {
        self.with_tab(|tab| {
            let element = tab
                .find_element(selector)
                .map_err(|e| anyhow::anyhow!("selector '{selector}' not found: {e}"))?;
            element
                .click()
                .map_err(|e| anyhow::anyhow!("focus failed: {e}"))?;
            tab.type_str(text)
                .map_err(|e| anyhow::anyhow!("typing failed: {e}"))?;
            Ok(format!("typed into {selector}"))
        })
    }

    pub fn extract(&self) -> anyhow::Result<(String, String, String)> {
        self.with_tab(ok_page)
    }

    pub fn screenshot(&self) -> anyhow::Result<Vec<u8>> {
        self.with_tab(|tab| {
            tab.capture_screenshot(
                headless_chrome::protocol::cdp::Page::CaptureScreenshotFormatOption::Png,
                None,
                None,
                true,
            )
            .map_err(|e| anyhow::anyhow!("screenshot failed: {e}"))
        })
    }

    pub fn url(&self) -> Option<String> {
        self.with_tab(|tab| Ok(tab.get_url().to_string())).ok()
    }
}

fn ok_page(tab: &Tab) -> anyhow::Result<(String, String, String)> {
    let url = tab.get_url().to_string();
    let title = tab.get_title().unwrap_or_default();
    let html = tab
        .get_content()
        .map_err(|e| anyhow::anyhow!("could not read page content: {e}"))?;
    let base = url::Url::parse(&url)
        .unwrap_or_else(|_| url::Url::parse("https://example.com").expect("static url"));
    let page = crate::web::scrape::extract(&html, &base, &url, 200, false);
    let markdown = if page.markdown.is_empty() { page.text } else { page.markdown };
    Ok((title, markdown, url))
}

/// Download a URL straight to the thread workspace.
pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dir: &std::path::Path,
) -> anyhow::Result<String> {
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("download returned HTTP {}", resp.status());
    }
    let name = url
        .split('/')
        .last()
        .unwrap_or("download.bin")
        .split('?')
        .next()
        .unwrap_or("download.bin");
    let name = if name.is_empty() { "download.bin" } else { name };
    std::fs::create_dir_all(dir)?;
    let path = dir.join(name);
    let bytes = resp.bytes().await?;
    std::fs::write(&path, &bytes)?;
    Ok(format!("{} ({} bytes)", path.display(), bytes.len()))
}
