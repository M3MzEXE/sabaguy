use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use base64::Engine;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::PermissionMode;
use crate::events::EventBus;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAction {
    pub id: String,
    pub kind: String,
    pub preview: String,
    pub approved: bool,
}

#[derive(Default)]
struct Inner {
    pending: HashMap<String, tokio::sync::oneshot::Sender<bool>>,
    abort: AtomicBool,
}

#[derive(Default)]
pub struct ComputerState {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotInfo {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    pub saved_path: Option<String>,
}

impl ComputerState {
    pub fn abort(&self) {
        self.inner.lock().abort.store(true, Ordering::SeqCst);
    }

    pub fn is_aborted(&self) -> bool {
        self.inner.lock().abort.load(Ordering::SeqCst)
    }

    pub fn clear_abort(&self) {
        self.inner.lock().abort.store(false, Ordering::SeqCst);
    }

    pub fn resolve(&self, id: &str, approved: bool) -> bool {
        let sender = self.inner.lock().pending.remove(id);
        if let Some(tx) = sender {
            let _ = tx.send(approved);
            true
        } else {
            false
        }
    }

    /// Gate a physical action behind user approval according to policy.
    pub async fn authorize(
        &self,
        bus: &EventBus,
        conversation: &str,
        kind: &str,
        preview: &str,
        mode: PermissionMode,
        allowlist: &[String],
        timeout_secs: u64,
    ) -> bool {
        match mode {
            PermissionMode::Deny => false,
            PermissionMode::Allowlist if allowlist.iter().any(|a| a == kind) => true,
            PermissionMode::Allowlist => false,
            PermissionMode::Ask => {
                let id = uuid::Uuid::new_v4().to_string();
                let (tx, rx) = tokio::sync::oneshot::channel();
                self.inner.lock().pending.insert(id.clone(), tx);
                bus.permission(
                    conversation,
                    json!({ "id": id, "kind": kind, "preview": preview }),
                );
                match tokio::time::timeout(std::time::Duration::from_secs(timeout_secs.clamp(10, 3600)), rx).await {
                    Ok(Ok(approved)) => approved,
                    _ => {
                        self.inner.lock().pending.remove(&id);
                        false
                    }
                }
            }
        }
    }
}

pub fn capture_screenshot(save_dir: Option<&str>) -> anyhow::Result<ScreenshotInfo> {
    let screens = screenshots::Screen::all()
        .map_err(|e| anyhow::anyhow!("failed to enumerate displays: {e}"))?;
    // Capture the display under the cursor; fall back to the first one.
    let cursor_screen = enigo::Enigo::new(&enigo::Settings::default())
        .ok()
        .and_then(|enigo| {
            use enigo::Mouse;
            enigo.location().ok()
        })
        .and_then(|(x, y)| screenshots::Screen::from_point(x, y).ok());
    let screen = match cursor_screen {
        Some(s) => s,
        None => screens
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("no display found"))?,
    };
    let image = screen
        .capture()
        .map_err(|e| anyhow::anyhow!("screen capture failed: {e}"))?;
    let width = image.width();
    let height = image.height();
    let raw = image.as_raw();
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| anyhow::anyhow!("png header failed: {e}"))?;
        writer
            .write_image_data(raw)
            .map_err(|e| anyhow::anyhow!("png encode failed: {e}"))?;
    }

    let saved_path = if let Some(dir) = save_dir {
        if !dir.is_empty() {
            std::fs::create_dir_all(dir)?;
            let path = std::path::Path::new(dir)
                .join(format!("shot-{}.png", chrono::Utc::now().format("%Y%m%d-%H%M%S")));
            std::fs::write(&path, &png)?;
            Some(path.display().to_string())
        } else {
            None
        }
    } else {
        None
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    Ok(ScreenshotInfo {
        data_url: format!("data:image/png;base64,{b64}"),
        width,
        height,
        saved_path,
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputAction {
    pub action: String,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub amount: Option<i32>,
}

impl InputAction {
    pub fn preview(&self) -> String {
        match self.action.as_str() {
            "click" => format!("Click at ({}, {})", self.x.unwrap_or(0), self.y.unwrap_or(0)),
            "move" => format!("Move mouse to ({}, {})", self.x.unwrap_or(0), self.y.unwrap_or(0)),
            "type" => format!("Type text: {:?}", truncate(self.text.as_deref().unwrap_or(""), 80)),
            "key" => format!("Press key: {}", self.key.as_deref().unwrap_or("")),
            "hotkey" => format!("Press hotkey: {}", self.key.as_deref().unwrap_or("")),
            "scroll" => format!("Scroll by {}", self.amount.unwrap_or(0)),
            other => format!("Input action: {other}"),
        }
    }
}

pub fn perform_input(action: &InputAction) -> anyhow::Result<()> {
    use enigo::{Axis, Button, Coordinate, Direction, Enigo, Keyboard, Mouse, Settings};

    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow::anyhow!("input backend unavailable: {e}"))?;

    match action.action.as_str() {
        "click" => {
            enigo
                .move_mouse(action.x.unwrap_or(0), action.y.unwrap_or(0), Coordinate::Abs)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            enigo
                .button(Button::Left, Direction::Click)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        "move" => {
            enigo
                .move_mouse(action.x.unwrap_or(0), action.y.unwrap_or(0), Coordinate::Abs)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        "type" => {
            enigo
                .text(action.text.as_deref().unwrap_or(""))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        "key" => {
            let key = parse_key(action.key.as_deref().unwrap_or(""))?;
            enigo.key(key, Direction::Click).map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        "hotkey" => {
            let parts: Vec<&str> = action.key.as_deref().unwrap_or("").split('+').collect();
            let mut keys = Vec::new();
            for p in parts {
                keys.push(parse_key(p)?);
            }
            if let Some((last, mods)) = keys.split_last() {
                for m in mods {
                    let _ = enigo.key(*m, Direction::Press);
                }
                let _ = enigo.key(*last, Direction::Click);
                for m in mods.iter().rev() {
                    let _ = enigo.key(*m, Direction::Release);
                }
            }
        }
        "scroll" => {
            let amount = action.amount.unwrap_or(0);
            enigo
                .scroll(amount, Axis::Vertical)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        other => anyhow::bail!("unknown input action '{other}'"),
    }
    Ok(())
}

fn parse_key(name: &str) -> anyhow::Result<enigo::Key> {
    use enigo::Key;
    let key = match name.trim().to_lowercase().as_str() {
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "escape" | "esc" => Key::Escape,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "ctrl" | "control" => Key::Control,
        "alt" => Key::Alt,
        "shift" => Key::Shift,
        "win" | "meta" => Key::Meta,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        single if single.chars().count() == 1 => Key::Unicode(single.chars().next().unwrap()),
        other => anyhow::bail!("unknown key '{other}'"),
    };
    Ok(key)
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}
