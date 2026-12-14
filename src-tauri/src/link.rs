//! LAN link server: the Android app pairs with the PC over HTTP + WebSocket.
//!
//! Pairing: the user sets a password on the PC (Settings -> Mobile link) and
//! types it on the phone. POST /api/pair with that password returns a session
//! token required by every other endpoint. All model work stays on the PC;
//! the phone only streams chat, attachments, and call audio/camera frames.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket},
        Path as AxPath, Query, State, WebSocketUpgrade,
    },
    http::{header, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{delete, get, post},
    Router,
};
use base64::Engine;
use serde_json::{json, Value};
use tokio::net::TcpListener;

use crate::harness::orchestrator::TurnRequest;
use crate::AppState;

#[derive(Clone)]
struct LinkState {
    app: Arc<AppState>,
    token: Arc<parking_lot::Mutex<Option<String>>>,
}

fn json_err(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

/// Check the bearer token on every protected endpoint.
fn authorized(state: &LinkState, headers: &axum::http::HeaderMap) -> bool {
    let expected = state.token.lock().clone().unwrap_or_default();
    if expected.is_empty() {
        return false;
    }
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.strip_prefix("Bearer ").unwrap_or(v) == expected)
        .unwrap_or(false)
}

macro_rules! guard {
    ($state:expr, $req:expr) => {
        if !authorized($state, $req) {
            return json_err(StatusCode::UNAUTHORIZED, "pair with the password first");
        }
    };
}

/// Spawn the link server and return its task handle so it can be restarted
/// when the user changes link settings at runtime.
pub fn spawn(app: Arc<AppState>, port: u16) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = serve(app, port).await {
            crate::logs::log(format!("link server error: {e}"));
        }
    })
}

pub async fn serve(app: Arc<AppState>, port: u16) -> anyhow::Result<()> {
    let state = LinkState {
        app,
        token: Arc::new(parking_lot::Mutex::new(None)),
    };

    let router = Router::new()
        .route("/", get(index))
        .route("/api/health", get(health))
        .route("/api/pair", post(pair))
        .route("/api/models", get(models))
        .route("/api/lmstudio", get(lmstudio))
        .route("/api/conversations", get(conversations))
        .route("/api/conversations/:id", get(messages).delete(remove_conversation))
        .route("/api/conversations", post(new_conversation))
        .route("/api/memories", get(memories).post(add_memory))
        .route("/api/profile", get(profile).post(update_profile))
        .route("/api/files", get(files_list))
        .route("/api/file", get(file_read))
        .route("/api/search", get(search))
        .route("/api/fetch", get(fetch))
        .route("/api/attachment", post(attachment))
        .route("/api/tts", post(tts))
        .route("/api/stt", post(stt))
        .route("/api/media", get(media))
        .route("/ws", get(ws_handler))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = TcpListener::bind(addr).await?;
    crate::logs::log(format!("link server listening on {addr}"));
    axum::serve(listener, router).await?;
    Ok(())
}

async fn index() -> Response {
    let body = include_str!("../mobile/index.html");
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        body,
    )
        .into_response()
}

async fn health(State(state): State<LinkState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "name": "Sabaguy",
        "version": crate::update::CURRENT_VERSION,
        "requiresPairing": state.token.lock().is_none(),
    }))
}

async fn pair(State(state): State<LinkState>, Json(body): Json<Value>) -> Response {
    let password = state.app.config.read().link.password.clone();
    let given = body["password"].as_str().unwrap_or("");
    if password.is_empty() {
        return json_err(
            StatusCode::BAD_REQUEST,
            "no link password is set on the PC yet. Set one in Settings -> Mobile link.",
        );
    }
    if given != password {
        return json_err(StatusCode::UNAUTHORIZED, "wrong password");
    }
    let token = uuid::Uuid::new_v4().to_string();
    *state.token.lock() = Some(token.clone());
    Json(json!({ "token": token })).into_response()
}

async fn models(State(state): State<LinkState>, headers: axum::http::HeaderMap) -> Response {
    guard!(&state, &headers);
    let out = state.app.router.list_models().await;
    Json(out).into_response()
}

async fn lmstudio(State(state): State<LinkState>, headers: axum::http::HeaderMap) -> Response {
    guard!(&state, &headers);
    let base = state.app.config.read().providers.lmstudio.base_url.clone();
    let http = reqwest::Client::new();
    match crate::llm::lmstudio::list_models(&http, &base).await {
        Ok(models) => Json(json!(models)).into_response(),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, e),
    }
}

async fn conversations(State(state): State<LinkState>, headers: axum::http::HeaderMap) -> Response {
    guard!(&state, &headers);
    match state.app.store.list_conversations() {
        Ok(list) => Json(json!(list)).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn messages(
    State(state): State<LinkState>,
    AxPath(id): AxPath<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    match state.app.store.load_messages(&id) {
        Ok(list) => Json(json!(list)).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn remove_conversation(
    State(state): State<LinkState>,
    AxPath(id): AxPath<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    let _ = state.app.store.delete_conversation(&id);
    Json(json!({ "ok": true })).into_response()
}

async fn new_conversation(State(state): State<LinkState>, headers: axum::http::HeaderMap) -> Response {
    guard!(&state, &headers);
    match state.app.store.create_conversation("New conversation") {
        Ok(id) => Json(json!({ "id": id })).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn memories(State(state): State<LinkState>, headers: axum::http::HeaderMap) -> Response {
    guard!(&state, &headers);
    match state.app.store.list_memories() {
        Ok(list) => Json(json!(list)).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn add_memory(State(state): State<LinkState>, headers: axum::http::HeaderMap, Json(body): Json<Value>) -> Response {
    guard!(&state, &headers);
    let text = body["text"].as_str().unwrap_or("");
    let tags = body["tags"].as_str().unwrap_or("");
    match state.app.store.add_memory(text, tags) {
        Ok(id) => Json(json!({ "id": id })).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn profile(State(state): State<LinkState>, headers: axum::http::HeaderMap) -> Response {
    guard!(&state, &headers);
    Json(crate::profile::load(&state.app.store)).into_response()
}

async fn update_profile(State(state): State<LinkState>, headers: axum::http::HeaderMap, Json(body): Json<Value>) -> Response {
    guard!(&state, &headers);
    match crate::profile::merge(&state.app.store, &body) {
        Ok(profile) => Json(profile).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn files_list(
    State(state): State<LinkState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    let cfg = state.app.config.read().files.clone();
    let path = params.get("path").cloned().unwrap_or_default();
    let path = if path.trim().is_empty() {
        state.app.data_dir.join("projects").display().to_string()
    } else {
        path
    };
    match crate::tools::files::list_dir(&cfg, &path) {
        Ok(list) => Json(json!(list)).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn file_read(
    State(state): State<LinkState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    let cfg = state.app.config.read().files.clone();
    let path = params.get("path").cloned().unwrap_or_default();
    match crate::tools::files::read_file(&cfg, &path) {
        Ok(content) => Json(json!({ "content": content })).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn search(
    State(state): State<LinkState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    let query = params.get("q").cloned().unwrap_or_default();
    match state.app.web.search(&query, 6).await {
        Ok(results) => Json(json!(results)).into_response(),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

async fn fetch(
    State(state): State<LinkState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    let url = params.get("url").cloned().unwrap_or_default();
    match state.app.web.fetch(&url).await {
        Ok(page) => Json(json!(page)).into_response(),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

/// Phone -> PC attachment: a base64 data URL or raw bytes saved into the workspace.
async fn attachment(
    State(state): State<LinkState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Response {
    guard!(&state, &headers);
    let conversation = params.get("conversation").cloned().unwrap_or_default();
    let name = params.get("name").cloned().unwrap_or_else(|| "attachment.bin".into());
    let mime = params.get("mime").cloned().unwrap_or_else(|| "application/octet-stream".into());
    let workspace = crate::tools::files::workspace_root(&state.app.data_dir, &conversation).join("attachments");
    if let Err(e) = std::fs::create_dir_all(&workspace) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let path = workspace.join(&name);
    if let Err(e) = std::fs::write(&path, &body) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let data_url = format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&body)
    );
    Json(json!({ "path": path.display().to_string(), "dataUrl": data_url })).into_response()
}

/// Native TTS on the PC; returns the WAV URL to play on the phone.
async fn tts(State(state): State<LinkState>, headers: axum::http::HeaderMap, Json(body): Json<Value>) -> Response {
    guard!(&state, &headers);
    let text = body["text"].as_str().unwrap_or("").to_string();
    let model_id = body["modelId"].as_str().unwrap_or("kokoro-multi-fp32").to_string();
    let speaker = body["speakerId"].as_i64().unwrap_or(0) as i32;
    let provider = body["provider"].as_str().map(str::to_string);
    let data_dir = state.app.data_dir.clone();
    let engine = state.app.tts.clone();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| format!("http://{h}"))
        .unwrap_or_else(|| "http://localhost".to_string());
    match tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let dir = crate::models::models_dir(&data_dir).join("tts").join(&model_id);
        let _info = engine.ensure(&dir, provider.as_deref().unwrap_or("cpu"))?;
        let (samples, rate) = engine.synthesize(&text, 1.0, speaker, None)?;
        let out_dir = crate::models::models_dir(&data_dir).join("_tts");
        std::fs::create_dir_all(&out_dir)?;
        let name = format!("{}.wav", uuid::Uuid::new_v4());
        if !sherpa_onnx::write(&out_dir.join(&name).display().to_string(), &samples, rate as i32) {
            anyhow::bail!("could not write audio");
        }
        Ok(json!({ "path": format!("_tts/{name}"), "sampleRate": rate }))
    })
    .await
    {
        Ok(Ok(result)) => {
            let url = format!("{host}/api/media?path={}", result["path"].as_str().unwrap_or(""));
            Json(json!({ "url": url, "sampleRate": result["sampleRate"] })).into_response()
        }
        Ok(Err(e)) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Speech-to-text on the PC via an audio-capable model: WAV in, transcript out.
async fn stt(State(state): State<LinkState>, headers: axum::http::HeaderMap, body: Bytes) -> Response {
    guard!(&state, &headers);
    let wav = base64::engine::general_purpose::STANDARD.encode(&body);
    let audio_url = format!("data:audio/wav;base64,{wav}");
    let cfg = state.app.config.read().clone();
    let messages = vec![json!({
        "role": "user",
        "content": [
            { "type": "text", "text": "Transcribe this audio exactly. Reply with only the transcript." },
            { "type": "input_audio", "input_audio": { "data": wav, "format": "wav" } }
        ]
    })];
    let mut sink = |_d: &str| {};
    let _ = audio_url;
    match state
        .app
        .router
        .complete(&cfg, crate::config::ModelCategory::Chat, None, &messages, &[], None, &mut sink)
        .await
    {
        Ok((completion, _)) => Json(json!({ "text": completion.text.trim() })).into_response(),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, e.message),
    }
}

/// Serve media files (e.g. synthesized WAVs) to the phone.
async fn media(
    State(state): State<LinkState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    guard!(&state, &headers);
    let path = params.get("path").cloned().unwrap_or_default();
    let root = crate::models::models_dir(&state.app.data_dir);
    let Some(file) = crate::models::safe_join(&root, &path).filter(|p| p.is_file()) else {
        return json_err(StatusCode::NOT_FOUND, "not found");
    };
    match std::fs::read(&file) {
        Ok(bytes) => (
            [(header::CONTENT_TYPE, crate::models::mime_for(&file))],
            bytes,
        )
            .into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Chat + events over one WebSocket: client sends turns, server streams events.
async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<LinkState>,
    req: axum::http::Request<axum::body::Body>,
) -> Response {
    // WebSocket has no headers after upgrade; accept ?token= as well.
    let token_ok = authorized(&state, req.headers())
        || req
            .uri()
            .query()
            .and_then(|q| {
                let expected = state.token.lock().clone().unwrap_or_default();
                if expected.is_empty() {
                    return None;
                }
                q.split('&')
                    .find_map(|p| p.strip_prefix("token="))
                    .map(|t| t == expected)
            })
            .unwrap_or(false);
    if !token_ok {
        return json_err(StatusCode::UNAUTHORIZED, "pair first");
    }
    ws.on_upgrade(move |socket| handle_socket(state, socket))
}

async fn handle_socket(state: LinkState, mut socket: WebSocket) {
    let mut events = state.app.bus.broadcast.subscribe();
    let (mut sender, mut receiver) = socket.split();

    // Fan-out harness events to the client.
    let mut send_task = tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            let text = serde_json::to_string(&event).unwrap_or_default();
            if sender.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        let Ok(text) = msg.into_text() else { continue };
        let Ok(req) = serde_json::from_str::<TurnRequest>(&text) else {
            let _ = state.app.bus.error("", "bad turn request");
            continue;
        };
        let state = state.clone();
        tokio::spawn(async move {
            let orchestrator = state.app.orchestrator.clone();
            if let Err(e) = orchestrator.run_turn(state.app.clone(), req).await {
                state.app.bus.error("", &format!("turn failed: {e}"));
            }
        });
    }
    send_task.abort();
}

use futures_util::{SinkExt, StreamExt};
