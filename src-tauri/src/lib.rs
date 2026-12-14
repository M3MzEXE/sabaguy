pub mod cli;
pub mod commands;
pub mod config;
pub mod events;
pub mod g2p;
pub mod harness;
pub mod link;
pub mod llm;
pub mod logs;
pub mod mcp;
pub mod models;
pub mod profile;
pub mod scheduler;
pub mod skills;
pub mod startup;
pub mod store;
pub mod tools;
pub mod tts;
pub mod update;
pub mod web;

use std::sync::Arc;


use crate::config::AppConfig;
use crate::events::EventBus;
use crate::harness::orchestrator::Orchestrator;
use crate::harness::planner::Planner;
use crate::harness::registry::ToolRegistry;
use crate::llm::router::Router;
use crate::skills::SkillStore;
use crate::store::MemoryStore;
use crate::tools::computer::ComputerState;

pub struct AppState {
    pub app: tauri::AppHandle,
    pub config: parking_lot::RwLock<AppConfig>,
    pub config_path: std::path::PathBuf,
    pub store: MemoryStore,
    pub bus: Arc<EventBus>,
    pub router: Arc<Router>,
    pub registry: Arc<ToolRegistry>,
    pub skills: Arc<SkillStore>,
    pub planner: Arc<Planner>,
    pub orchestrator: Arc<Orchestrator>,
    pub computer: Arc<ComputerState>,
    pub browser: Arc<tools::browser::BrowserState>,
    pub tts: Arc<tts::TtsEngine>,
    pub web: Arc<web::WebModule>,
    pub mcp: Arc<mcp::host::McpHost>,
    pub data_dir: std::path::PathBuf,
    /// Timestamps of recent autonomous turns, for the hourly budget.
    pub auto_runs: parking_lot::Mutex<Vec<chrono::DateTime<chrono::Utc>>>,
    /// The user can pause the agent to take control of the browser or terminal.
    pub agent_paused: std::sync::atomic::AtomicBool,
}

impl AppState {
    /// Reserve a slot for an autonomous turn when under the hourly budget.
    pub fn allow_auto_run(&self, max_per_hour: u32) -> bool {
        let now = chrono::Utc::now();
        let mut runs = self.auto_runs.lock();
        runs.retain(|t| now.signed_duration_since(*t) < chrono::Duration::hours(1));
        if runs.len() as u32 >= max_per_hour {
            return false;
        }
        runs.push(now);
        true
    }
}

pub fn run() {
    let data_dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("sabaguy");
    let protocol_root = data_dir.join("models");

    tauri::Builder::default()
        // Model files on disk are served to the WebView as model:// (http://model.localhost).
        .register_uri_scheme_protocol(models::PROTOCOL, move |_app, request| {
            model_protocol_response(&protocol_root, request.uri().path())
        })
        // A second launch (e.g. autostart plus a manual start) focuses this instance
        // instead of running a second scheduler on the same database.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main(app);
        }))
        .setup(move |app| {
            use tauri::Manager;

            let state = commands::bootstrap(&data_dir, app.handle().clone())
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            app.manage(state.clone());

            setup_tray(app)?;

            // Started by the boot entry in tray mode: stay hidden.
            if let Some(window) = app.get_webview_window("main") {
                if !startup::launched_for_tray() {
                    let _ = window.show();
                }
            }

            scheduler::start(state.clone());
            if state.config.read().link.enabled {
                let link_state = state.clone();
                let port = state.config.read().link.port;
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = link::serve(link_state, port).await {
                        crate::logs::log(format!("link server error: {e}"));
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::save_config,
            commands::get_settings_view,
            commands::list_models,
            commands::lmstudio_models,
            commands::lmstudio_action,
            commands::new_conversation,
            commands::list_conversations,
            commands::load_conversation,
            commands::send_message,
            commands::cancel_turn,
            commands::rename_conversation,
            commands::delete_conversation,
            commands::set_reaction,
            commands::edit_message,
            commands::regenerate,
            commands::list_memories,
            commands::add_memory,
            commands::delete_memory,
            commands::pin_memory,
            commands::profile_get,
            commands::profile_merge,
            commands::tasks_list,
            commands::task_create,
            commands::task_delete,
            commands::task_toggle,
            commands::thread_workspace,
            commands::files_list,
            commands::files_read,
            commands::files_write,
            commands::files_media,
            commands::models_list,
            commands::model_download,
            commands::model_delete,
            commands::model_extract,
            commands::tts_info,
            commands::tts_speak,
            commands::git_status,
            commands::git_diff,
            commands::git_log,
            commands::list_skills,
            commands::save_skill,
            commands::delete_skill,
            commands::preview_skill,
            commands::run_script_skill,
            commands::list_tools,
            commands::web_fetch,
            commands::web_search,
            commands::mcp_list_servers,
            commands::mcp_connect,
            commands::mcp_disconnect,
            commands::mcp_tool_call,
            commands::computer_screenshot,
            commands::computer_perform,
            commands::computer_respond,
            commands::browser_peek,
            commands::browser_headed,
            commands::set_browser_headed,
            commands::set_paused,
            commands::is_paused,
            commands::computer_abort,
            commands::check_for_updates,
            commands::install_update,
            commands::get_startup,
            commands::set_startup,
            commands::app_version,
            commands::open_logs,
            commands::openrouter_models,
        ])
        .run(tauri::generate_context!())
        .expect("error while running sabaguy");
}

fn model_protocol_response(
    root: &std::path::Path,
    path: &str,
) -> tauri::http::Response<std::borrow::Cow<'static, [u8]>> {
    use std::borrow::Cow;
    let response = |status: u16| {
        tauri::http::Response::builder()
            .status(status)
            .header("Access-Control-Allow-Origin", "*")
    };
    let Some(file) = models::safe_join(root, path).filter(|p| p.is_file()) else {
        return response(404)
            .body(Cow::Borrowed(&b"not found"[..]))
            .expect("valid response");
    };
    match std::fs::read(&file) {
        Ok(bytes) => response(200)
            .header("Content-Type", models::mime_for(&file))
            .body(Cow::Owned(bytes))
            .expect("valid response"),
        Err(e) => response(500)
            .body(Cow::Owned(e.to_string().into_bytes()))
            .expect("valid response"),
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id(app, "show", "Show Sabaguy", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("Sabaguy")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => focus_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                focus_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn focus_main(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
