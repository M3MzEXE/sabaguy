use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter};

pub const EVENT_NAME: &str = "harness://event";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessEvent {
    pub kind: String,
    pub data: serde_json::Value,
}impl HarnessEvent {
    pub fn new(kind: impl Into<String>, data: serde_json::Value) -> Self {
        Self {
            kind: kind.into(),
            data,
        }
    }
}

pub struct EventBus {
    app: AppHandle,
    /// Fan-out for the mobile link server (WebSocket subscribers).
    pub broadcast: tokio::sync::broadcast::Sender<HarnessEvent>,
}

impl EventBus {
    pub fn new(app: AppHandle) -> Self {
        let (broadcast, _rx) = tokio::sync::broadcast::channel(512);
        Self { app, broadcast }
    }

    pub fn emit(&self, event: HarnessEvent) {
        let _ = self.app.emit(EVENT_NAME, event.clone());
        let _ = self.broadcast.send(event);
    }

    pub fn token(&self, conversation: &str, run_id: &str, delta: &str) {
        self.emit(HarnessEvent::new(
            "token",
            json!({ "conversation": conversation, "run": run_id, "delta": delta }),
        ));
    }

    pub fn run_state(&self, conversation: &str, run_id: &str, state: &str, detail: serde_json::Value) {
        self.emit(HarnessEvent::new(
            "run_state",
            json!({ "conversation": conversation, "run": run_id, "state": state, "detail": detail }),
        ));
    }

    pub fn tool(&self, conversation: &str, name: &str, phase: &str, detail: serde_json::Value) {
        self.emit(HarnessEvent::new(
            "tool",
            json!({ "conversation": conversation, "name": name, "phase": phase, "detail": detail }),
        ));
    }

    pub fn step(&self, conversation: &str, index: usize, title: &str, status: &str) {
        self.emit(HarnessEvent::new(
            "step",
            json!({ "conversation": conversation, "index": index, "title": title, "status": status }),
        ));
    }

    pub fn permission(&self, conversation: &str, request: serde_json::Value) {
        self.emit(HarnessEvent::new(
            "permission",
            json!({ "conversation": conversation, "request": request }),
        ));
    }

    pub fn error(&self, conversation: &str, message: &str) {
        self.emit(HarnessEvent::new(
            "error",
            json!({ "conversation": conversation, "message": message }),
        ));
    }
}
