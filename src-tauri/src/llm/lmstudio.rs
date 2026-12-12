//! LM Studio native integration.
//!
//! Two surface areas are used:
//! - The native REST API (`GET /api/v0/models`) for rich model metadata: load
//!   state, model type (llm / vlm / embeddings), architecture, context length.
//! - The documented `lms` CLI for actions the REST API does not expose as
//!   stable HTTP endpoints: loading, unloading and downloading models.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LmStudioModelInfo {
    pub id: String,
    /// "loaded" or "not-loaded".
    pub state: String,
    /// "llm", "vlm" or "embeddings".
    pub kind: String,
    pub publisher: String,
    pub arch: String,
    pub compatibility_type: String,
    pub quantization: String,
    pub max_context_length: u64,
}

impl LmStudioModelInfo {
    pub fn loaded(&self) -> bool {
        self.state == "loaded"
    }

    pub fn vision_capable(&self) -> bool {
        self.kind == "vlm"
    }

    pub fn tool_use_hint(&self) -> bool {
        // LM Studio does not report tool support in the native listing; LLMs and
        // VLMs generally support the OpenAI tool protocol, embeddings do not.
        self.kind == "llm" || self.kind == "vlm"
    }
}

#[derive(Debug, Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    data: Vec<RawModel>,
}

#[derive(Debug, Deserialize)]
struct RawModel {
    #[serde(default)]
    id: String,
    #[serde(default)]
    state: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    arch: String,
    #[serde(default)]
    compatibility_type: String,
    #[serde(default)]
    quantization: String,
    #[serde(default)]
    max_context_length: u64,
}

/// Query the native model endpoint. Returns a descriptive error when the
/// server is not reachable so the UI can show an offline state.
pub async fn list_models(
    http: &reqwest::Client,
    base_url: &str,
) -> Result<Vec<LmStudioModelInfo>, String> {
    let base = base_url.trim_end_matches('/');
    let url = format!("{base}/api/v0/models");
    let resp = http
        .get(&url)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| format!("LM Studio is not reachable at {base}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "LM Studio returned HTTP {} from {url}. Update LM Studio if the native API is unavailable.",
            resp.status()
        ));
    }
    let parsed: ModelsResponse = resp
        .json()
        .await
        .map_err(|e| format!("could not decode LM Studio model list: {e}"))?;
    let mut models: Vec<LmStudioModelInfo> = parsed
        .data
        .into_iter()
        .filter(|m| !m.id.is_empty())
        .map(|m| LmStudioModelInfo {
            id: m.id,
            state: if m.state.is_empty() { "not-loaded".into() } else { m.state },
            kind: if m.kind.is_empty() { "llm".into() } else { m.kind },
            publisher: m.publisher,
            arch: m.arch,
            compatibility_type: m.compatibility_type,
            quantization: m.quantization,
            max_context_length: m.max_context_length,
        })
        .collect();
    models.sort_by(|a, b| b.loaded().cmp(&a.loaded()).then(a.id.cmp(&b.id)));
    Ok(models)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LmsAction {
    Load,
    Unload,
    Download,
}

impl LmsAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "load" => Some(Self::Load),
            "unload" => Some(Self::Unload),
            "download" => Some(Self::Download),
            _ => None,
        }
    }
}

/// Run an action through the `lms` CLI. The CLI is the documented interface for
/// model management; we surface its output verbatim in the UI.
pub async fn run_action(
    action: LmsAction,
    model: &str,
) -> Result<serde_json::Value, String> {
    let model = model.trim();
    if model.is_empty() {
        return Err("model id is required".into());
    }
    let args: Vec<&str> = match action {
        LmsAction::Load => vec!["load", model],
        LmsAction::Unload => vec!["unload", model],
        LmsAction::Download => vec!["get", model, "--yes"],
    };

    let output = tokio::process::Command::new("lms")
        .args(&args)
        .output()
        .await
        .map_err(|e| {
            format!(
                "could not run `lms {}`: {e}. Open LM Studio once so its CLI is installed, \
                 or add it to PATH.",
                args.join(" ")
            )
        })?;

    Ok(serde_json::json!({
        "ok": output.status.success(),
        "code": output.status.code(),
        "command": format!("lms {}", args.join(" ")),
        "stdout": String::from_utf8_lossy(&output.stdout),
        "stderr": String::from_utf8_lossy(&output.stderr),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_detection() {
        let vlm = LmStudioModelInfo {
            id: "qwen2-vl".into(),
            state: "loaded".into(),
            kind: "vlm".into(),
            publisher: String::new(),
            arch: String::new(),
            compatibility_type: String::new(),
            quantization: String::new(),
            max_context_length: 32_000,
        };
        assert!(vlm.vision_capable());
        assert!(vlm.loaded());
        assert!(vlm.tool_use_hint());

        let embed = LmStudioModelInfo {
            kind: "embeddings".into(),
            state: "not-loaded".into(),
            ..vlm
        };
        assert!(!embed.vision_capable());
        assert!(!embed.loaded());
        assert!(!embed.tool_use_hint());
    }

    #[test]
    fn parses_action_names() {
        assert_eq!(LmsAction::parse("load"), Some(LmsAction::Load));
        assert_eq!(LmsAction::parse("unload"), Some(LmsAction::Unload));
        assert_eq!(LmsAction::parse("download"), Some(LmsAction::Download));
        assert_eq!(LmsAction::parse("explode"), None);
    }
}
