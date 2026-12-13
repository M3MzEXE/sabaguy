pub mod lmstudio;
pub mod router;

use std::collections::BTreeMap;

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::{AppConfig, ModelCategory};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Completion {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    #[serde(default)]
    pub usage: Option<Value>,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    OpenRouter,
    LmStudio,
}

impl ProviderKind {
    pub fn label(&self) -> &'static str {
        match self {
            ProviderKind::OpenRouter => "openrouter",
            ProviderKind::LmStudio => "lmstudio",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModelRef {
    pub provider: ProviderKind,
    pub model: String,
}

/// Parse a routing entry: either `model` (defaults to OpenRouter) or `provider:model`,
/// e.g. `lmstudio:qwen2.5-7b-instruct`.
pub fn parse_model_ref(spec: &str) -> ModelRef {
    if let Some(rest) = spec.strip_prefix("lmstudio:") {
        return ModelRef {
            provider: ProviderKind::LmStudio,
            model: rest.trim().to_string(),
        };
    }
    if let Some(rest) = spec.strip_prefix("openrouter:") {
        return ModelRef {
            provider: ProviderKind::OpenRouter,
            model: rest.trim().to_string(),
        };
    }
    ModelRef {
        provider: ProviderKind::OpenRouter,
        model: spec.trim().to_string(),
    }
}

#[derive(Debug)]
pub struct LlmError {
    pub message: String,
    pub retryable: bool,
}

impl LlmError {
    pub fn retryable(msg: impl Into<String>) -> Self {
        Self { message: msg.into(), retryable: true }
    }
    pub fn fatal(msg: impl Into<String>) -> Self {
        Self { message: msg.into(), retryable: false }
    }
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LlmError {}

#[async_trait]
pub trait LlmClient: Send + Sync {
    async fn chat(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[ToolSpec],
        reasoning: Option<Value>,
        on_token: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<Completion, LlmError>;

    async fn list_models(&self) -> Result<Vec<String>, LlmError>;
}

/// Map the composer's thinking level to provider reasoning parameters.
/// `off` disables reasoning, low/medium/max pick an effort, `default` omits it.
pub fn reasoning_param(level: &str) -> Option<Value> {
    match level {
        "off" => Some(json!({ "enabled": false })),
        "low" => Some(json!({ "effort": "low" })),
        "medium" => Some(json!({ "effort": "medium" })),
        "max" => Some(json!({ "effort": "high" })),
        _ => None,
    }
}

pub struct HttpLlmClient {
    pub kind: ProviderKind,
    pub http: reqwest::Client,
    pub base_url: String,
    pub api_key: String,
    pub referer: String,
    pub title: String,
    pub temperature: f32,
    pub max_tokens: u32,
}

impl HttpLlmClient {
    pub fn from_config(kind: ProviderKind, cfg: &AppConfig) -> Self {
        let (base_url, api_key, referer, title) = match kind {
            ProviderKind::OpenRouter => (
                cfg.providers.openrouter.base_url.clone(),
                cfg.providers.openrouter.api_key.clone(),
                cfg.providers.openrouter.referer.clone(),
                cfg.providers.openrouter.title.clone(),
            ),
            ProviderKind::LmStudio => (
                cfg.providers.lmstudio.base_url.clone(),
                cfg.providers.lmstudio.api_key.clone(),
                String::new(),
                String::new(),
            ),
        };
        Self {
            kind,
            http: reqwest::Client::new(),
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            referer,
            title,
            temperature: cfg.agent.temperature,
            max_tokens: cfg.agent.max_tokens,
        }
    }

    fn request_builder(&self, url: &str) -> reqwest::RequestBuilder {
        let mut rb = self.http.post(url);
        if !self.api_key.is_empty() {
            rb = rb.bearer_auth(&self.api_key);
        }
        if self.kind == ProviderKind::OpenRouter {
            rb = rb
                .header("HTTP-Referer", &self.referer)
                .header("X-Title", &self.title);
        }
        rb
    }
}

#[async_trait]
impl LlmClient for HttpLlmClient {
    async fn chat(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[ToolSpec],
        reasoning: Option<Value>,
        on_token: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<Completion, LlmError> {
        let url = format!("{}/chat/completions", self.base_url);
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true },
            "temperature": self.temperature,
            "max_tokens": self.max_tokens,
        });
        // Sent as given: callers only set this when they mean it (e.g. a
        // zero reasoning budget during voice calls).
        if let Some(reasoning) = reasoning {
            body["reasoning"] = reasoning;
        }
        if !tools.is_empty() {
            body["tools"] = Value::Array(
                tools
                    .iter()
                    .map(|t| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": t.name,
                                "description": t.description,
                                "parameters": t.parameters,
                            }
                        })
                    })
                    .collect(),
            );
            body["tool_choice"] = json!("auto");
        }

        let resp = self
            .request_builder(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::retryable(format!("request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            let retryable = status.as_u16() == 429 || status.is_server_error();
            return Err(if retryable {
                LlmError::retryable(format!("{status}: {text}"))
            } else {
                LlmError::fatal(format!("{status}: {text}"))
            });
        }

        let mut acc = Completion { model: Some(model.to_string()), ..Default::default() };
        let mut calls: BTreeMap<usize, ToolCall> = BTreeMap::new();
        let mut parser = SseParser::default();
        let mut stream = resp.bytes_stream();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| LlmError::retryable(format!("stream error: {e}")))?;
            for line in parser.push(&chunk) {
                let Some(payload) = line.strip_prefix("data:") else { continue };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(payload) else { continue };
                if v["usage"].is_object() {
                    acc.usage = Some(v["usage"].clone());
                }
                let choice = &v["choices"][0];
                if let Some(delta) = choice["delta"]["content"].as_str() {
                    if !delta.is_empty() {
                        acc.text.push_str(delta);
                        on_token(delta);
                    }
                }
                if let Some(tcs) = choice["delta"]["tool_calls"].as_array() {
                    for tc in tcs {
                        let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                        let entry = calls.entry(idx).or_default();
                        if let Some(id) = tc["id"].as_str() {
                            entry.id = id.to_string();
                        }
                        if let Some(name) = tc["function"]["name"].as_str() {
                            entry.name.push_str(name);
                        }
                        if let Some(args) = tc["function"]["arguments"].as_str() {
                            entry.arguments.push_str(args);
                        }
                    }
                }
                if let Some(fr) = choice["finish_reason"].as_str() {
                    acc.finish_reason = Some(fr.to_string());
                }
            }
        }

        acc.tool_calls = calls.into_values().collect();
        Ok(acc)
    }

    async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let url = format!("{}/models", self.base_url);
        let mut rb = self.http.get(&url);
        if !self.api_key.is_empty() {
            rb = rb.bearer_auth(&self.api_key);
        }
        let resp = rb
            .send()
            .await
            .map_err(|e| LlmError::retryable(format!("models request failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(LlmError::fatal(format!("models: {}", resp.status())));
        }
        let v: Value = resp
            .json()
            .await
            .map_err(|e| LlmError::fatal(format!("models decode: {e}")))?;
        let mut out = Vec::new();
        if let Some(arr) = v["data"].as_array() {
            for m in arr {
                if let Some(id) = m["id"].as_str() {
                    out.push(id.to_string());
                }
            }
        }
        out.sort();
        Ok(out)
    }
}

/// Resolve which model category a turn should use based on request hints and tools.
pub fn category_for_turn(has_tools: bool, wants_vision: bool, explicit: Option<ModelCategory>) -> ModelCategory {
    if let Some(c) = explicit {
        return c;
    }
    if wants_vision {
        return ModelCategory::Vision;
    }
    if has_tools {
        return ModelCategory::Agentic;
    }
    ModelCategory::Chat
}

pub fn client_for(kind: ProviderKind, cfg: &AppConfig) -> HttpLlmClient {
    HttpLlmClient::from_config(kind, cfg)
}

/// Splits an SSE byte stream into complete lines without corrupting UTF-8
/// characters that arrive split across network chunks.
#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let rest = self.buf.split_off(pos + 1);
            let line_bytes = std::mem::replace(&mut self.buf, rest);
            lines.push(String::from_utf8_lossy(&line_bytes).trim().to_string());
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_handles_split_utf8() {
        let text = "data: {\"choices\":[{\"delta\":{\"content\":\"h\u{e9}llo\"}}]}\n";
        let bytes = text.as_bytes();
        let split = text.find('\u{e9}').unwrap();
        let mut parser = SseParser::default();
        // Split inside the two-byte é sequence.
        let mut lines = parser.push(&bytes[..split + 1]);
        lines.extend(parser.push(&bytes[split + 1..]));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("h\u{e9}llo"), "got: {}", lines[0]);
    }

    #[test]
    fn sse_parser_batches_multiple_lines() {
        let mut parser = SseParser::default();
        let lines = parser.push(b"data: a\n\ndata: b\n");
        assert_eq!(lines, vec!["data: a".to_string(), String::new(), "data: b".to_string()]);
    }
}
