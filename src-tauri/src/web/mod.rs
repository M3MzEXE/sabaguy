pub mod search;
pub mod scrape;

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageData {
    pub url: String,
    pub final_url: String,
    pub status: u16,
    pub title: String,
    pub text: String,
    pub markdown: String,
    pub links: Vec<Link>,
    pub tables: Vec<Vec<Vec<String>>>,
    pub meta: std::collections::BTreeMap<String, String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub text: String,
    pub href: String,
}

pub struct WebModule {
    pub http: reqwest::Client,
    pub config: parking_lot::RwLock<AppConfig>,
}

impl WebModule {
    pub fn new(cfg: &AppConfig) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(cfg.web.user_agent.clone())
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::limited(8))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            config: parking_lot::RwLock::new(cfg.clone()),
        }
    }

    pub fn update_config(&self, cfg: &AppConfig) {
        *self.config.write() = cfg.clone();
    }

    pub async fn search(&self, query: &str, count: usize) -> anyhow::Result<Vec<SearchResult>> {
        let cfg = self.config.read().clone();
        search::search(&self.http, &cfg.web, query, count).await
    }

    pub async fn fetch(&self, url: &str) -> anyhow::Result<PageData> {
        let cfg = self.config.read().clone();
        scrape::fetch_page(&self.http, &cfg.web, url).await
    }
}
