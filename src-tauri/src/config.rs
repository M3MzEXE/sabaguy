use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub providers: Providers,
    pub routing: Routing,
    pub web: WebConfig,
    pub agent: AgentConfig,
    pub computer: ComputerConfig,
    pub files: FilesConfig,
    pub proactive: ProactiveConfig,
    pub startup: StartupConfig,
    pub link: LinkConfig,
    pub mcp: McpConfig,
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        ConfigTemplate::default().into()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Providers {
    pub openrouter: OpenRouterConfig,
    pub lmstudio: LmStudioConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenRouterConfig {
    pub api_key: String,
    pub base_url: String,
    pub referer: String,
    pub title: String,
}

impl Default for OpenRouterConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            base_url: "https://openrouter.ai/api/v1".into(),
            referer: "https://sabaguy.app".into(),
            title: "Sabaguy".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LmStudioConfig {
    pub base_url: String,
    pub api_key: String,
}

impl Default for LmStudioConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:1234/v1".into(),
            api_key: "lm-studio".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelCategory {
    Chat,
    Coding,
    Vision,
    Fast,
    Agentic,
}

impl ModelCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            ModelCategory::Chat => "chat",
            ModelCategory::Coding => "coding",
            ModelCategory::Vision => "vision",
            ModelCategory::Fast => "fast",
            ModelCategory::Agentic => "agentic",
        }
    }

    pub fn all() -> [ModelCategory; 5] {
        [
            ModelCategory::Chat,
            ModelCategory::Coding,
            ModelCategory::Vision,
            ModelCategory::Fast,
            ModelCategory::Agentic,
        ]
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Routing {
    pub chat: Vec<String>,
    pub coding: Vec<String>,
    pub vision: Vec<String>,
    pub fast: Vec<String>,
    pub agentic: Vec<String>,
    pub describe_images: bool,
    /// Context window in tokens per model id, used for history compaction.
    pub context_windows: std::collections::BTreeMap<String, usize>,
}

impl Routing {
    pub fn context_window_for(&self, model: &str) -> Option<usize> {
        let bare = model.trim_start_matches("lmstudio:").trim_start_matches("openrouter:");
        self.context_windows
            .get(model)
            .or_else(|| self.context_windows.get(bare))
            .copied()
    }
}

impl Routing {
    pub fn chain(&self, category: ModelCategory) -> &[String] {
        match category {
            ModelCategory::Chat => &self.chat,
            ModelCategory::Coding => &self.coding,
            ModelCategory::Vision => &self.vision,
            ModelCategory::Fast => &self.fast,
            ModelCategory::Agentic => &self.agentic,
        }
    }

    pub fn chain_mut(&mut self, category: ModelCategory) -> &mut Vec<String> {
        match category {
            ModelCategory::Chat => &mut self.chat,
            ModelCategory::Coding => &mut self.coding,
            ModelCategory::Vision => &mut self.vision,
            ModelCategory::Fast => &mut self.fast,
            ModelCategory::Agentic => &mut self.agentic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchProvider {
    Builtin,
    Searxng,
    Brave,
    Tavily,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    pub search_provider: SearchProvider,
    pub searxng_url: String,
    pub brave_api_key: String,
    pub tavily_api_key: String,
    pub scrape_api_key: String,
    pub scrape_api_base: String,
    pub user_agent: String,
    pub max_bytes: usize,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            search_provider: SearchProvider::Builtin,
            searxng_url: "http://localhost:8888".into(),
            brave_api_key: String::new(),
            tavily_api_key: String::new(),
            scrape_api_key: String::new(),
            scrape_api_base: "https://r.jina.ai".into(),
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Sabaguy/1.1".into(),
            max_bytes: 2_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    Ask,
    Allowlist,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanningMode {
    /// Plan only when the request looks multi-step and tools exist.
    Auto,
    Always,
    Never,
}

impl Default for PlanningMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub max_steps: usize,
    pub max_tokens: u32,
    pub temperature: f32,
    pub system_prompt: String,
    pub memory_recall_limit: usize,
    pub history_limit: usize,
    pub planning: PlanningMode,
    /// Command the agent runs to verify coding work (e.g. `npm test`). Empty disables.
    pub verify_command: String,
    /// Tokens kept free for the reply when compacting history.
    pub compaction_reserve: usize,
    /// Default context window when a model has none configured.
    pub context_window_default: usize,
    /// Extract durable facts into memory after each turn (extra model call).
    pub auto_memory: bool,
    /// Let the model rename threads after the first exchange (extra model call).
    pub auto_title: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_steps: 12,
            max_tokens: 2048,
            temperature: 0.4,
            system_prompt: String::new(),
            memory_recall_limit: 12,
            history_limit: 40,
            planning: PlanningMode::Auto,
            verify_command: String::new(),
            compaction_reserve: 4096,
            context_window_default: 32_000,
            auto_memory: false,
            auto_title: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ComputerConfig {
    pub permission: PermissionMode,
    pub allowlist: Vec<String>,
    pub screenshot_dir: String,
    pub confirm_timeout_secs: u64,
}

impl Default for ComputerConfig {
    fn default() -> Self {
        Self {
            permission: PermissionMode::Ask,
            allowlist: vec!["screenshot".into()],
            screenshot_dir: String::new(),
            confirm_timeout_secs: 120,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub servers: Vec<McpServerConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesConfig {
    /// Directories the file and git tools may touch. Empty means no restriction.
    pub allowed_roots: Vec<String>,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self { allowed_roots: Vec::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProactiveConfig {
    /// Run the scheduler and let the agent act on its own.
    pub enabled: bool,
    /// How often the scheduler checks for due tasks, in seconds.
    pub tick_seconds: u64,
    /// Automatically run a model turn for due tasks instead of only notifying.
    pub auto_run: bool,
    /// Maximum background turns per hour across all tasks.
    pub max_runs_per_hour: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkConfig {
    /// Serve the mobile link server (Android app connects over LAN).
    pub enabled: bool,
    /// Password the user types on PC and mobile to pair. Empty disables pairing.
    pub password: String,
    /// TCP port for the link server.
    pub port: u16,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            password: String::new(),
            port: 7357,
        }
    }
}

impl Default for ProactiveConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            tick_seconds: 30,
            auto_run: true,
            max_runs_per_hour: 12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupMode {
    /// Show the main window on launch.
    Window,
    /// Start hidden in the system tray.
    Tray,
}

impl Default for StartupMode {
    fn default() -> Self {
        Self::Window
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StartupConfig {
    /// Register a per-user Run entry so Sabaguy starts with Windows.
    pub autostart: bool,
    /// What the boot launch does: show the window or stay in the tray.
    pub mode: StartupMode,
}

impl Default for StartupConfig {
    fn default() -> Self {
        Self { autostart: false, mode: StartupMode::Window }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub name: String,
    #[serde(default = "default_transport")]
    pub transport: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Environment for stdio servers.
    #[serde(default)]
    pub env: std::collections::HashMap<String, String>,
    /// HTTP headers for remote servers (e.g. Authorization).
    #[serde(default)]
    pub headers: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_transport() -> String {
    "stdio".into()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub theme: String,
    pub accent: String,
    pub right_panel_open: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: "wabi-sabi".into(),
            accent: "clay".into(),
            right_panel_open: true,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct ConfigTemplate {
    #[serde(default)]
    providers: Providers,
    #[serde(default)]
    routing: Routing,
    #[serde(default)]
    web: WebConfig,
    #[serde(default)]
    agent: AgentConfig,
    #[serde(default)]
    computer: ComputerConfig,
    #[serde(default)]
    files: FilesConfig,
    #[serde(default)]
    proactive: ProactiveConfig,
    #[serde(default)]
    startup: StartupConfig,
    #[serde(default)]
    link: LinkConfig,
    #[serde(default)]
    mcp: McpConfig,
    #[serde(default)]
    ui: UiConfig,
}

impl From<ConfigTemplate> for AppConfig {
    fn from(t: ConfigTemplate) -> Self {
        Self {
            providers: t.providers,
            routing: t.routing,
            web: t.web,
            agent: t.agent,
            computer: t.computer,
            files: t.files,
            proactive: t.proactive,
            startup: t.startup,
            link: t.link,
            mcp: t.mcp,
            ui: t.ui,
        }
    }
}

pub fn load_or_create(path: &Path) -> anyhow::Result<AppConfig> {
    if path.exists() {
        let raw = std::fs::read_to_string(path)?;
        let cfg: AppConfig = toml::from_str(&raw)?;
        return Ok(cfg);
    }
    let mut cfg = AppConfig::default();
    // New installs sandbox file tools to the app's project folder by default.
    if let Some(parent) = path.parent() {
        cfg.files.allowed_roots = vec![parent.join("projects").display().to_string()];
    }
    save(path, &cfg)?;
    Ok(cfg)
}

pub fn save(path: &Path, cfg: &AppConfig) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = toml::to_string_pretty(cfg)?;
    let header = "# Sabaguy configuration. Keys stay on this machine.\n\
                  # See README.md for every option.\n\n";
    let mut file = std::fs::File::create(path)?;
    file.write_all(header.as_bytes())?;
    file.write_all(body.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_still_parses() {
        // Shape written by 1.0: no planning, files, proactive or startup keys.
        let old = r#"
[providers.openrouter]
api_key = "sk-old"
base_url = "https://openrouter.ai/api/v1"

[routing]
chat = ["openai/gpt-4o-mini"]
describe_images = true

[web]
search_provider = "searxng"
searxng_url = "http://localhost:8888"

[agent]
max_steps = 8
temperature = 0.3

[computer]
permission = "ask"

[ui]
theme = "wabi-sabi"
"#;
        let cfg: AppConfig = toml::from_str(old).unwrap();
        assert_eq!(cfg.providers.openrouter.api_key, "sk-old");
        assert_eq!(cfg.agent.max_steps, 8);
        assert_eq!(cfg.agent.planning, PlanningMode::Auto);
        assert!(!cfg.startup.autostart);
        assert_eq!(cfg.startup.mode, StartupMode::Window);
        assert!(cfg.proactive.enabled);
        assert!(cfg.files.allowed_roots.is_empty());
        assert_eq!(cfg.web.search_provider, SearchProvider::Searxng);
    }
}