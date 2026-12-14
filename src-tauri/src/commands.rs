use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, State};

use crate::config::{self, AppConfig};
use crate::events::EventBus;
use crate::harness::orchestrator::{Orchestrator, TurnRequest};
use crate::harness::planner::Planner;
use crate::harness::registry::ToolRegistry;
use crate::llm::router::Router;
use crate::mcp::host::McpHost;
use crate::skills::SkillStore;
use crate::store::MemoryStore;
use crate::tools::computer::ComputerState;
use crate::web::WebModule;
use crate::AppState;

type S<'a> = State<'a, Arc<AppState>>;

pub fn bootstrap(data_dir: &Path, app: AppHandle) -> anyhow::Result<Arc<AppState>> {
    std::fs::create_dir_all(data_dir)?;
    crate::logs::init(data_dir);
    let config_path = data_dir.join("sabaguy.toml");
    let cfg = config::load_or_create(&config_path)?;

    let store = MemoryStore::open(&data_dir.join("sabaguy.sqlite3"))?;
    let bus = Arc::new(EventBus::new(app.clone()));
    let router = Arc::new(Router::new(&cfg));
    let registry = Arc::new(ToolRegistry::new());
    let skills = Arc::new(SkillStore::load(&data_dir.join("skills"))?);
    let planner = Arc::new(Planner);
    let orchestrator = Arc::new(Orchestrator::new());
    let computer = Arc::new(ComputerState::default());
    let browser = Arc::new(crate::tools::browser::BrowserState::new());
    let tts = Arc::new(crate::tts::TtsEngine::new());
    let web = Arc::new(WebModule::new(&cfg));
    let mcp = Arc::new(McpHost::new(cfg.mcp.servers.clone()));

    let state = Arc::new(AppState {
        app: app.clone(),
        config: parking_lot::RwLock::new(cfg.clone()),
        config_path,
        store,
        bus,
        router,
        registry,
        skills,
        planner,
        orchestrator,
        computer,
        browser,
        tts,
        web,
        mcp,
        data_dir: data_dir.to_path_buf(),
        auto_runs: parking_lot::Mutex::new(Vec::new()),
        agent_paused: std::sync::atomic::AtomicBool::new(false),
        link_handle: parking_lot::Mutex::new(None),
    });

    crate::tools::register_all(&state.registry, state.clone());

    let enabled: Vec<String> = cfg
        .mcp
        .servers
        .iter()
        .filter(|s| s.enabled)
        .map(|s| s.name.clone())
        .collect();
    let state_for_mcp = state.clone();
    tauri::async_runtime::spawn(async move {
        for name in enabled {
            if state_for_mcp.mcp.connect(&name).await.is_ok() {
                state_for_mcp.mcp.register_tools(
                    &state_for_mcp.registry,
                    state_for_mcp.clone(),
                );
            }
        }
    });

    Ok(state)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    providers: Value,
    routing: crate::config::Routing,
    web: Value,
    agent: crate::config::AgentConfig,
    computer: crate::config::ComputerConfig,
    paths: Value,
    mcp: Vec<crate::mcp::host::ServerStatus>,
    mcp_servers: Vec<crate::config::McpServerConfig>,
    files: crate::config::FilesConfig,
    proactive: crate::config::ProactiveConfig,
    startup: crate::startup::StartupState,
    version: String,
    link: Value,
}

fn settings_view(state: &AppState) -> SettingsView {
    let cfg = state.config.read();
    SettingsView {
        providers: json!({
            "openrouter": {
                "baseUrl": cfg.providers.openrouter.base_url,
                "hasKey": !cfg.providers.openrouter.api_key.is_empty()
            },
            "lmstudio": {
                "baseUrl": cfg.providers.lmstudio.base_url,
                "hasKey": !cfg.providers.lmstudio.api_key.is_empty()
            }
        }),
        routing: cfg.routing.clone(),
        web: json!({
            "searchProvider": cfg.web.search_provider,
            "searxngUrl": cfg.web.searxng_url,
            "hasBraveKey": !cfg.web.brave_api_key.is_empty(),
            "hasTavilyKey": !cfg.web.tavily_api_key.is_empty(),
            "hasScrapeKey": !cfg.web.scrape_api_key.is_empty(),
            "scrapeApiBase": cfg.web.scrape_api_base
        }),
        agent: cfg.agent.clone(),
        computer: cfg.computer.clone(),
        paths: json!({
            "configFile": state.config_path.display().to_string(),
            "dataDir": state.data_dir.display().to_string(),
            "skillsDir": state.skills.dir().display().to_string()
        }),
        mcp: state.mcp.statuses(),
        mcp_servers: cfg.mcp.servers.clone(),
        files: cfg.files.clone(),
        proactive: cfg.proactive.clone(),
        startup: crate::startup::state(cfg.startup.mode),
        version: crate::update::CURRENT_VERSION.to_string(),
        link: json!({
            "enabled": cfg.link.enabled,
            "hasPassword": !cfg.link.password.is_empty(),
            "port": cfg.link.port,
            "running": state.link_handle.lock().is_some(),
        }),
    }
}

#[tauri::command]
pub fn get_config(state: S<'_>) -> AppConfig {
    state.config.read().clone()
}

#[tauri::command]
pub fn get_settings_view(state: S<'_>) -> SettingsView {
    settings_view(&state)
}

#[tauri::command]
pub fn save_config(state: S<'_>, patch: Value) -> Result<SettingsView, String> {
    let mut cfg = state.config.read().clone();
    merge_patch(&mut cfg, &patch);
    config::save(&state.config_path, &cfg).map_err(|e| e.to_string())?;
    *state.config.write() = cfg.clone();
    state.router.reconfigure(&cfg);
    state.web.update_config(&cfg);
    state.mcp.set_configs(cfg.mcp.servers.clone());
    state.skills.reload().map_err(|e| e.to_string())?;

    // (Re)start the mobile link server when link settings change.
    if cfg.link.enabled && !cfg.link.password.is_empty() {
        if state.link_handle.lock().is_none() {
            *state.link_handle.lock() = Some(crate::link::spawn(state.inner().clone(), cfg.link.port));
        }
    } else if let Some(handle) = state.link_handle.lock().take() {
        handle.abort();
    }
    Ok(settings_view(&state))
}

/// Merge a UI patch into config. Secrets are only overwritten when a non-empty
/// value is supplied, so the UI never has to round-trip keys it cannot see.
fn merge_patch(cfg: &mut AppConfig, patch: &Value) {
    if let Some(v) = patch.get("providers") {
        if let Some(k) = v.pointer("/openrouter/apiKey").and_then(|k| k.as_str()) {
            if !k.is_empty() {
                cfg.providers.openrouter.api_key = k.to_string();
            }
        }
        if let Some(u) = v.pointer("/openrouter/baseUrl").and_then(|u| u.as_str()) {
            if !u.is_empty() {
                cfg.providers.openrouter.base_url = u.to_string();
            }
        }
        if let Some(k) = v.pointer("/lmstudio/apiKey").and_then(|k| k.as_str()) {
            if !k.is_empty() {
                cfg.providers.lmstudio.api_key = k.to_string();
            }
        }
        if let Some(u) = v.pointer("/lmstudio/baseUrl").and_then(|u| u.as_str()) {
            if !u.is_empty() {
                cfg.providers.lmstudio.base_url = u.to_string();
            }
        }
    }
    if let Some(v) = patch.get("routing") {
        if let Ok(r) = serde_json::from_value::<crate::config::Routing>(v.clone()) {
            cfg.routing = r;
        }
    }
    if let Some(v) = patch.get("web") {
        if let Some(p) = v.get("searchProvider") {
            if let Ok(sp) = serde_json::from_value(p.clone()) {
                cfg.web.search_provider = sp;
            }
        }
        for (field, target) in [
            ("searxngUrl", &mut cfg.web.searxng_url),
            ("scrapeApiBase", &mut cfg.web.scrape_api_base),
        ] {
            if let Some(s) = v.get(field).and_then(|s| s.as_str()) {
                if !s.is_empty() {
                    *target = s.to_string();
                }
            }
        }
        for (field, target) in [
            ("braveApiKey", &mut cfg.web.brave_api_key),
            ("tavilyApiKey", &mut cfg.web.tavily_api_key),
            ("scrapeApiKey", &mut cfg.web.scrape_api_key),
        ] {
            if let Some(s) = v.get(field).and_then(|s| s.as_str()) {
                if !s.is_empty() {
                    *target = s.to_string();
                }
            }
        }
    }
    if let Some(v) = patch.get("agent") {
        if let Ok(a) = serde_json::from_value::<crate::config::AgentConfig>(v.clone()) {
            cfg.agent = a;
        }
    }
    if let Some(v) = patch.get("computer") {
        if let Ok(c) = serde_json::from_value::<crate::config::ComputerConfig>(v.clone()) {
            cfg.computer = c;
        }
    }
    if let Some(v) = patch.get("ui") {
        if let Ok(u) = serde_json::from_value::<crate::config::UiConfig>(v.clone()) {
            cfg.ui = u;
        }
    }
    if let Some(v) = patch.get("files") {
        if let Ok(f) = serde_json::from_value::<crate::config::FilesConfig>(v.clone()) {
            cfg.files = f;
        }
    }
    if let Some(v) = patch.get("link") {
        if let Some(enabled) = v.get("enabled").and_then(|b| b.as_bool()) {
            cfg.link.enabled = enabled;
        }
        if let Some(password) = v.get("password").and_then(|p| p.as_str()) {
            if !password.is_empty() {
                cfg.link.password = password.to_string();
            }
        }
        if let Some(port) = v.get("port").and_then(|p| p.as_u64()) {
            if (1..=65535).contains(&port) {
                cfg.link.port = port as u16;
            }
        }
    }
    if let Some(v) = patch.get("proactive") {
        if let Ok(p) = serde_json::from_value::<crate::config::ProactiveConfig>(v.clone()) {
            cfg.proactive = p;
        }
    }
    if let Some(v) = patch.get("mcp") {
        if let Some(servers) = v.get("servers") {
            if let Ok(s) = serde_json::from_value::<Vec<crate::config::McpServerConfig>>(servers.clone()) {
                cfg.mcp.servers = s;
            }
        }
    }
}

#[tauri::command]
pub async fn list_models(state: S<'_>) -> Result<Vec<Value>, String> {
    Ok(state.router.list_models().await)
}

/// Native LM Studio model listing with load state and capabilities.
#[tauri::command]
pub async fn lmstudio_models(
    state: S<'_>,
) -> Result<Vec<crate::llm::lmstudio::LmStudioModelInfo>, String> {
    let base = state.config.read().providers.lmstudio.base_url.clone();
    let http = reqwest::Client::new();
    crate::llm::lmstudio::list_models(&http, &base).await
}

/// Load, unload or download an LM Studio model through the `lms` CLI.
#[tauri::command]
pub async fn lmstudio_action(action: String, model: String) -> Result<Value, String> {
    let action = crate::llm::lmstudio::LmsAction::parse(&action)
        .ok_or_else(|| format!("unknown LM Studio action '{action}'"))?;
    crate::llm::lmstudio::run_action(action, &model).await
}

#[tauri::command]
pub fn new_conversation(state: S<'_>) -> Result<String, String> {
    state
        .store
        .create_conversation("New conversation")
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_conversations(state: S<'_>) -> Result<Vec<crate::store::ConversationSummary>, String> {
    state.store.list_conversations().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn load_conversation(state: S<'_>, id: String) -> Result<Vec<crate::store::Message>, String> {
    state.store.load_messages(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn send_message(state: S<'_>, request: TurnRequest) -> Result<String, String> {
    let conversation = request.conversation.clone();
    spawn_turn(state.inner().clone(), request);
    Ok(conversation)
}

#[tauri::command]
pub fn cancel_turn(state: S<'_>, conversation: String) -> bool {
    state.orchestrator.cancel(&conversation)
}

#[tauri::command]
pub fn list_memories(state: S<'_>) -> Result<Vec<crate::store::Memory>, String> {
    state.store.list_memories().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_memory(state: S<'_>, text: String, tags: Option<String>) -> Result<i64, String> {
    state
        .store
        .add_memory(&text, tags.as_deref().unwrap_or(""))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_memory(state: S<'_>, id: i64) -> Result<(), String> {
    state.store.delete_memory(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_skills(state: S<'_>) -> Vec<crate::skills::SkillSummary> {
    state.skills.list()
}

#[tauri::command]
pub fn save_skill(state: S<'_>, skill: crate::skills::Skill) -> Result<(), String> {
    state.skills.save(&skill).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_skill(state: S<'_>, name: String) -> Result<(), String> {
    state.skills.delete(&name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn preview_skill(
    state: S<'_>,
    name: String,
    params: Option<std::collections::BTreeMap<String, String>>,
) -> Result<String, String> {
    state
        .skills
        .render(&name, &params.unwrap_or_default())
        .map_err(|e| e.to_string())
}

/// Run a script skill's command with the rendered body, returning its output.
#[tauri::command]
pub async fn run_script_skill(
    state: S<'_>,
    name: String,
    params: Option<std::collections::BTreeMap<String, String>>,
) -> Result<Value, String> {
    let skill = state
        .skills
        .get(&name)
        .ok_or_else(|| format!("skill '{name}' not found"))?;
    if skill.kind != crate::skills::SkillKind::Script {
        return Err("not a script skill".into());
    }
    if skill.command.trim().is_empty() {
        return Err("script skill has no command".into());
    }
    let rendered = state
        .skills
        .render(&name, &params.unwrap_or_default())
        .map_err(|e| e.to_string())?;

    let tmp = std::env::temp_dir().join(format!("sabaguy-skill-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let body_file = tmp.join("body.txt");
    std::fs::write(&body_file, rendered).map_err(|e| e.to_string())?;

    let mut cmd = if skill.command.to_lowercase().ends_with(".ps1") {
        let mut c = tokio::process::Command::new("powershell");
        c.args(["-NoProfile", "-File", &skill.command]);
        c
    } else {
        tokio::process::Command::new(&skill.command)
    };
    cmd.args(&skill.args).arg(body_file.to_string_lossy().to_string());

    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let output = cmd.output().await.map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(json!({
        "ok": output.status.success(),
        "code": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout),
        "stderr": String::from_utf8_lossy(&output.stderr),
    }))
}

#[tauri::command]
pub fn list_tools(state: S<'_>) -> Vec<crate::llm::ToolSpec> {
    state.registry.specs()
}

#[tauri::command]
pub async fn web_fetch(state: S<'_>, url: String) -> Result<crate::web::PageData, String> {
    state.web.fetch(&url).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn web_search(
    state: S<'_>,
    query: String,
    count: Option<usize>,
) -> Result<Vec<crate::web::SearchResult>, String> {
    state
        .web
        .search(&query, count.unwrap_or(5))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn mcp_list_servers(state: S<'_>) -> Vec<crate::mcp::host::ServerStatus> {
    state.mcp.statuses()
}

#[tauri::command]
pub async fn mcp_connect(state: S<'_>, name: String) -> Result<Vec<String>, String> {
    let tools = state.mcp.connect(&name).await.map_err(|e| e.to_string())?;
    state.mcp.register_tools(&state.registry, state.inner().clone());
    state
        .bus
        .emit(crate::events::HarnessEvent::new("tools_changed", json!({ "server": name })));
    Ok(tools)
}

#[tauri::command]
pub async fn mcp_disconnect(state: S<'_>, name: String) -> Result<(), String> {
    state.mcp.disconnect(&name, &state.registry).await;
    state
        .bus
        .emit(crate::events::HarnessEvent::new("tools_changed", json!({ "server": name })));
    Ok(())
}

#[tauri::command]
pub async fn mcp_tool_call(
    state: S<'_>,
    server: String,
    tool: String,
    args: Value,
) -> Result<Value, String> {
    state
        .mcp
        .call_tool(&server, &tool, args)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn computer_screenshot(state: S<'_>) -> Result<crate::tools::computer::ScreenshotInfo, String> {
    let dir = state.config.read().computer.screenshot_dir.clone();
    crate::tools::computer::capture_screenshot(Some(&dir)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn computer_perform(
    state: S<'_>,
    action: crate::tools::computer::InputAction,
    conversation: String,
) -> Result<Value, String> {
    state.computer.clear_abort();
    let cfg = state.config.read().clone();
    let preview = action.preview();
    let approved = state
        .computer
        .authorize(
            &state.bus,
            &conversation,
            &action.action,
            &preview,
            cfg.computer.permission,
            &cfg.computer.allowlist,
            cfg.computer.confirm_timeout_secs,
        )
        .await;
    if !approved {
        return Ok(json!({ "ok": false, "reason": "not approved" }));
    }
    if state.computer.is_aborted() {
        return Ok(json!({ "ok": false, "reason": "aborted" }));
    }
    crate::tools::computer::perform_input(&action).map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true, "performed": preview }))
}

#[tauri::command]
pub fn computer_respond(state: S<'_>, id: String, approved: bool) -> bool {
    state.computer.resolve(&id, approved)
}

#[tauri::command]
pub fn set_paused(state: S<'_>, paused: bool) {
    state
        .agent_paused
        .store(paused, std::sync::atomic::Ordering::SeqCst);
}

#[tauri::command]
pub fn is_paused(state: S<'_>) -> bool {
    state.agent_paused.load(std::sync::atomic::Ordering::SeqCst)
}

#[tauri::command]
pub fn browser_headed(state: S<'_>) -> bool {
    state.browser.is_headed()
}

#[tauri::command]
pub fn set_browser_headed(state: S<'_>, headed: bool) {
    state.browser.set_headed(headed);
}

/// Latest browser screenshot for the Computer status panel.
#[tauri::command]
pub async fn browser_peek(state: S<'_>) -> Result<String, String> {
    if !state.browser.has_session() {
        return Err("browser is not running".into());
    }
    let browser = state.browser.clone();
    let png = tokio::task::spawn_blocking(move || browser.screenshot())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    Ok(format!("data:image/png;base64,{b64}"))
}

#[tauri::command]
pub fn computer_abort(state: S<'_>) {
    state.computer.abort();
}

// ---------------------------------------------------------------------------
// Chat management and message actions
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn rename_conversation(state: S<'_>, id: String, title: String) -> Result<(), String> {
    state
        .store
        .rename_conversation(&id, title.trim())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_conversation(state: S<'_>, id: String) -> Result<(), String> {
    state.store.delete_conversation(&id).map_err(|e| e.to_string())?;
    // Don't leave scheduled tasks pointing at a deleted thread.
    for task in state.store.list_tasks().unwrap_or_default() {
        if task.conversation == id {
            let _ = state.store.detach_task(task.id);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn set_reaction(state: S<'_>, message_id: i64, reaction: String) -> Result<(), String> {
    state
        .store
        .set_reaction(message_id, &reaction)
        .map_err(|e| e.to_string())
}

/// Edit a user message, drop everything after it, and re-run the turn.
#[tauri::command]
pub fn edit_message(state: S<'_>, conversation: String, message_id: i64, text: String) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("message cannot be empty".into());
    }
    state
        .store
        .update_message(message_id, &text)
        .map_err(|e| e.to_string())?;
    state
        .store
        .delete_messages_after(&conversation, message_id)
        .map_err(|e| e.to_string())?;
    spawn_turn(
        state.inner().clone(),
        TurnRequest {
            conversation,
            text,
            category: None,
            images: Vec::new(),
            model: None,
            regenerate: true,
            thinking: None,
            force_plan: false,
            audio: Vec::new(),
            call: false,
        },
    );
    Ok(())
}

#[tauri::command]
pub fn regenerate(state: S<'_>, conversation: String, model: Option<String>) -> Result<(), String> {
    spawn_turn(
        state.inner().clone(),
        TurnRequest {
            conversation,
            text: String::new(),
            category: None,
            images: Vec::new(),
            model,
            regenerate: true,
            thinking: None,
            force_plan: false,
            audio: Vec::new(),
            call: false,
        },
    );
    Ok(())
}

fn spawn_turn(state: Arc<AppState>, request: TurnRequest) {
    let orchestrator = state.orchestrator.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = orchestrator.run_turn(state, request).await {
            eprintln!("turn failed: {e}");
        }
    });
}

// ---------------------------------------------------------------------------
// Always-on profile
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn profile_get(state: S<'_>) -> Value {
    crate::profile::load(&state.store)
}

#[tauri::command]
pub fn profile_merge(state: S<'_>, patch: Value) -> Result<Value, String> {
    crate::profile::merge(&state.store, &patch).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Scheduled tasks
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn tasks_list(state: S<'_>) -> Result<Vec<crate::store::ScheduledTask>, String> {
    state.store.list_tasks().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn task_create(state: S<'_>, task: Value) -> Result<Vec<crate::store::ScheduledTask>, String> {
    let schedule = crate::tools::parse_schedule(&task).map_err(|e| e.message)?;
    let next = crate::scheduler::next_run(&schedule, chrono::Local::now()).map(|d| d.to_rfc3339());
    state
        .store
        .create_task(
            task["title"].as_str().unwrap_or("task"),
            task["prompt"].as_str().unwrap_or(""),
            &schedule,
            task["conversation"].as_str().unwrap_or(""),
            next.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    state.store.list_tasks().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn task_delete(state: S<'_>, id: i64) -> Result<Vec<crate::store::ScheduledTask>, String> {
    state.store.delete_task(id).map_err(|e| e.to_string())?;
    state.store.list_tasks().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn task_toggle(state: S<'_>, id: i64, enabled: bool) -> Result<Vec<crate::store::ScheduledTask>, String> {
    let tasks = state.store.list_tasks().map_err(|e| e.to_string())?;
    let task = tasks
        .iter()
        .find(|t| t.id == id)
        .ok_or_else(|| format!("task {id} not found"))?;
    let next = if enabled {
        crate::scheduler::next_run(&task.schedule, chrono::Local::now()).map(|d| d.to_rfc3339())
    } else {
        None
    };
    state
        .store
        .set_task_enabled(id, enabled, next.as_deref())
        .map_err(|e| e.to_string())?;
    state.store.list_tasks().map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Files and git (UI-facing)
// ---------------------------------------------------------------------------

/// Absolute path of a thread's project workspace (created on demand).
#[tauri::command]
pub fn thread_workspace(state: S<'_>, conversation: String) -> Result<String, String> {
    let root = crate::tools::files::workspace_root(&state.data_dir, &conversation);
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Ok(root.display().to_string())
}

#[tauri::command]
pub fn files_list(state: S<'_>, path: String) -> Result<Vec<crate::tools::files::DirEntry>, String> {
    let cfg = state.config.read().files.clone();
    // Empty path opens the app project folder, where agent work happens.
    let path = if path.trim().is_empty() {
        state.data_dir.join("projects").display().to_string()
    } else {
        path
    };
    crate::tools::files::list_dir(&cfg, &path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pin_memory(state: S<'_>, id: i64, pinned: bool) -> Result<(), String> {
    state
        .store
        .set_memory_pinned(id, pinned)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn files_read(state: S<'_>, path: String) -> Result<String, String> {
    let cfg = state.config.read().files.clone();
    crate::tools::files::read_file(&cfg, &path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn files_write(state: S<'_>, path: String, content: String) -> Result<u64, String> {
    let cfg = state.config.read().files.clone();
    crate::tools::files::write_file(&cfg, &path, &content).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn git_status(repo: String) -> crate::tools::git::GitOutput {
    crate::tools::git::status(&repo).await
}

#[tauri::command]
pub async fn git_diff(repo: String, file: Option<String>) -> crate::tools::git::GitOutput {
    crate::tools::git::diff(&repo, file.as_deref(), false).await
}

#[tauri::command]
pub async fn git_log(repo: String) -> crate::tools::git::GitOutput {
    crate::tools::git::log(&repo, 20).await
}

// ---------------------------------------------------------------------------
// Updates and startup
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn check_for_updates() -> Result<crate::update::UpdateInfo, String> {
    let http = reqwest::Client::new();
    crate::update::check(&http).await
}

/// Download the installer and launch it, then quit. The installer replaces
/// this binary; user data in %APPDATA%\sabaguy is untouched.
#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    url: String,
    name: String,
) -> Result<(), String> {
    // The filename comes from the network: keep only a basename with an
    // installer extension so it can never write or run elsewhere.
    let safe_name = std::path::Path::new(&name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = safe_name.to_lowercase();
    if !(lower.ends_with(".exe") || lower.ends_with(".msi")) {
        return Err(format!("refusing to run unexpected installer name '{safe_name}'"));
    }
    if !url.starts_with("https://") {
        return Err("installer URL must be https".into());
    }
    let http = reqwest::Client::new();
    let path = crate::update::download_installer(&http, &url, &safe_name).await?;
    std::process::Command::new(&path)
        .spawn()
        .map_err(|e| format!("could not start installer: {e}"))?;
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn get_startup(state: S<'_>) -> crate::startup::StartupState {
    let mode = state.config.read().startup.mode;
    crate::startup::state(mode)
}

#[tauri::command]
pub fn set_startup(
    state: S<'_>,
    autostart: bool,
    mode: crate::config::StartupMode,
) -> Result<crate::startup::StartupState, String> {
    let applied = crate::startup::apply(autostart, mode).map_err(|e| e.to_string())?;
    let mut cfg = state.config.read().clone();
    cfg.startup.autostart = applied.autostart;
    cfg.startup.mode = mode;
    config::save(&state.config_path, &cfg).map_err(|e| e.to_string())?;
    *state.config.write() = cfg;
    Ok(applied)
}

/// OpenRouter model metadata: context length, input modalities and the
/// parameters each model supports. Used to pick models intelligently.
#[tauri::command]
pub async fn openrouter_models(state: S<'_>) -> Result<Value, String> {
    let client = state.router.client(crate::llm::ProviderKind::OpenRouter);
    let url = format!("{}/models", client.base_url);
    let mut rb = reqwest::Client::new().get(&url);
    if !client.api_key.is_empty() {
        rb = rb.bearer_auth(&client.api_key);
    }
    let resp = rb.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("OpenRouter models: HTTP {}", resp.status()));
    }
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    let out: Vec<Value> = v["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|m| {
                    json!({
                        "id": m["id"],
                        "name": m["name"],
                        "contextLength": m["context_length"],
                        "inputModalities": m["architecture"]["input_modalities"],
                        "supportedParameters": m["supported_parameters"],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(json!(out))
}

/// Read a local image/video/audio file as a data URL so the call canvas can
/// display media from the user's computer.
#[tauri::command]
pub fn files_media(state: S<'_>, path: String) -> Result<String, String> {
    let cfg = state.config.read().files.clone();
    let target = crate::tools::files::check_allowed(&cfg, std::path::Path::new(&path))
        .map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&target).map_err(|e| e.to_string())?;
    if meta.len() > 25 * 1024 * 1024 {
        return Err("media file is larger than 25 MB".into());
    }
    let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        other => return Err(format!("unsupported media type '.{other}'")),
    };
    use base64::Engine;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub path: String,
    pub size: u64,
}

/// Files present in the local model store.
#[tauri::command]
pub fn models_list(state: S<'_>, prefix: String) -> Vec<ModelFile> {
    let root = crate::models::models_dir(&state.data_dir);
    crate::models::list_files(&root, &prefix)
        .into_iter()
        .map(|(path, size)| ModelFile { path, size })
        .collect()
}

/// Install one model file, either from a URL (streamed with progress events)
/// or from a copy embedded in the app binary.
#[tauri::command]
pub async fn model_download(
    app: tauri::AppHandle,
    state: S<'_>,
    path: String,
    url: Option<String>,
    bundled: Option<String>,
) -> Result<u64, String> {
    use tauri::Emitter;
    use tokio::io::AsyncWriteExt;

    let root = crate::models::models_dir(&state.data_dir);
    let target = crate::models::safe_join(&root, &path)
        .ok_or_else(|| format!("invalid model path '{path}'"))?;
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }

    if let Some(key) = bundled {
        if let Some(asset) = app.asset_resolver().get(key.clone()) {
            tokio::fs::write(&target, &asset.bytes)
                .await
                .map_err(|e| e.to_string())?;
            return Ok(asset.bytes.len() as u64);
        }
        // No bundled copy in this build (e.g. a fresh clone): fall through to the URL.
    }

    let url = url.ok_or("either url or bundled is required")?;
    let mut resp = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download returned HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    let tmp = target.with_extension("part");
    let mut file = tokio::fs::File::create(&tmp).await.map_err(|e| e.to_string())?;
    let mut received: u64 = 0;
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        received += chunk.len() as u64;
        let _ = app.emit(
            "model_progress",
            json!({ "path": path, "received": received, "total": total }),
        );
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    tokio::fs::rename(&tmp, &target)
        .await
        .map_err(|e| e.to_string())?;
    Ok(received)
}

#[tauri::command]
pub fn model_delete(state: S<'_>, path: String) -> Result<(), String> {
    let root = crate::models::models_dir(&state.data_dir);
    let target = crate::models::safe_join(&root, &path)
        .ok_or_else(|| format!("invalid model path '{path}'"))?;
    std::fs::remove_file(&target).map_err(|e| e.to_string())
}

/// Extract a downloaded .tar.bz2 voice-model archive into the model store.
#[tauri::command]
pub async fn model_extract(state: S<'_>, path: String, dest: String) -> Result<u64, String> {
    let root = crate::models::models_dir(&state.data_dir);
    let archive = crate::models::safe_join(&root, &path)
        .ok_or_else(|| format!("invalid archive path '{path}'"))?;
    let target = crate::models::safe_join(&root, &dest)
        .ok_or_else(|| format!("invalid destination '{dest}'"))?;
    tokio::task::spawn_blocking(move || -> anyhow::Result<u64> {
        std::fs::create_dir_all(&target)?;
        let file = std::fs::File::open(&archive)?;
        let decoder = bzip2::read::BzDecoder::new(file);
        let mut tar = tar::Archive::new(decoder);
        let mut count = 0u64;
        for entry in tar.entries()? {
            let mut entry = entry?;
            entry.unpack_in(&target)?;
            count += 1;
        }
        std::fs::remove_file(&archive)?;
        Ok(count)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Load a voice model and report its capabilities.
#[tauri::command]
pub async fn tts_info(
    state: S<'_>,
    model_id: String,
    provider: Option<String>,
) -> Result<crate::tts::TtsInfo, String> {
    let dir = crate::models::models_dir(&state.data_dir)
        .join("tts")
        .join(&model_id);
    if !dir.exists() {
        return Err(format!("voice model '{model_id}' is not installed"));
    }
    let engine = state.tts.clone();
    let provider = provider.unwrap_or_else(|| "cpu".into());
    tokio::task::spawn_blocking(move || engine.ensure(&dir, &provider))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Synthesize speech natively and return the WAV file inside the model store.
#[tauri::command]
pub async fn tts_speak(
    state: S<'_>,
    text: String,
    model_id: String,
    speaker_id: Option<i32>,
    speed: Option<f32>,
    provider: Option<String>,
    language: Option<String>,
) -> Result<Value, String> {
    let data_dir = state.data_dir.clone();
    let engine = state.tts.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let dir = crate::models::models_dir(&data_dir)
            .join("tts")
            .join(&model_id);
        let info = engine.ensure(&dir, provider.as_deref().unwrap_or("cpu"))?;
        let (samples, rate) = engine.synthesize(
            &text,
            speed.unwrap_or(1.0),
            speaker_id.unwrap_or(0),
            language.as_deref(),
        )?;
        let out_dir = crate::models::models_dir(&data_dir).join("_tts");
        std::fs::create_dir_all(&out_dir)?;
        let name = format!("{}.wav", uuid::Uuid::new_v4());
        if !sherpa_onnx::write(
            &out_dir.join(&name).display().to_string(),
            &samples,
            rate as i32,
        ) {
            anyhow::bail!("could not write the synthesized audio");
        }
        Ok(json!({
            "path": format!("_tts/{name}"),
            "url": format!("http://model.localhost/_tts/{name}"),
            "sampleRate": rate,
            "durationMs": (samples.len() as f64 / rate.max(1) as f64 * 1000.0) as u64,
            "provider": info.provider
        }))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn app_version() -> String {
    crate::update::CURRENT_VERSION.to_string()
}

/// Open the log file in Explorer so users can attach it to a bug report.
#[tauri::command]
pub fn open_logs() -> Result<(), String> {
    let path = crate::logs::log_path().ok_or("log file is not available")?;
    std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_keeps_existing_secret() {
        let mut cfg = AppConfig::default();
        cfg.providers.openrouter.api_key = "keep-me".into();
        merge_patch(&mut cfg, &json!({ "providers": { "openrouter": { "apiKey": "" } } }));
        assert_eq!(cfg.providers.openrouter.api_key, "keep-me");
        merge_patch(&mut cfg, &json!({ "providers": { "openrouter": { "apiKey": "new" } } }));
        assert_eq!(cfg.providers.openrouter.api_key, "new");
    }
}
