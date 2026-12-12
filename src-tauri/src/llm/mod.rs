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
            "temperature": self.temperature,
            "max_tokens": self.max_tokens,
        });
        // Reasoning parameters are an OpenRouter extension; local servers may
        // reject unknown keys.
        if let Some(reasoning) = reasoning {
            if self.kind == ProviderKind::OpenRouter {
                body["reasoning"] = reasoning;
            }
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
        let mut buf = String::new();
        let mut stream = resp.bytes_stream();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| LlmError::retryable(format!("stream error: {e}")))?;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(pos) = buf.find('\n') {
                let line: String = buf.drain(..=pos).collect();
                let line = line.trim();
                let Some(payload) = line.strip_prefix("data:") else { continue };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(payload) else { continue };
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
