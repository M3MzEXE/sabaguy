use std::sync::Arc;

use parking_lot::RwLock;
use serde_json::Value;

use crate::config::{AppConfig, ModelCategory};
use crate::llm::{
    client_for, parse_model_ref, Completion, HttpLlmClient, LlmClient, LlmError, ModelRef,
    ProviderKind, ToolSpec,
};

pub struct Router {
    clients: RwLock<std::collections::HashMap<ProviderKind, Arc<HttpLlmClient>>>,
}

impl Router {
    pub fn new(cfg: &AppConfig) -> Self {
        let mut map = std::collections::HashMap::new();
        map.insert(ProviderKind::OpenRouter, Arc::new(client_for(ProviderKind::OpenRouter, cfg)));
        map.insert(ProviderKind::LmStudio, Arc::new(client_for(ProviderKind::LmStudio, cfg)));
        Self { clients: RwLock::new(map) }
    }

    pub fn reconfigure(&self, cfg: &AppConfig) {
        let mut map = self.clients.write();
        map.insert(ProviderKind::OpenRouter, Arc::new(client_for(ProviderKind::OpenRouter, cfg)));
        map.insert(ProviderKind::LmStudio, Arc::new(client_for(ProviderKind::LmStudio, cfg)));
    }

    pub fn client(&self, kind: ProviderKind) -> Arc<HttpLlmClient> {
        self.clients.read().get(&kind).cloned().expect("client always present")
    }

    /// Resolve the ordered fallback chain for a category, falling back to the chat chain.
    pub fn chain_for(cfg: &AppConfig, category: ModelCategory) -> Vec<ModelRef> {
        let mut specs: Vec<String> = cfg.routing.chain(category).to_vec();
        if specs.is_empty() && category != ModelCategory::Chat {
            specs = cfg.routing.chat.clone();
        }
        specs.retain(|s| !s.trim().is_empty());
        specs.iter().map(|s| parse_model_ref(s)).collect()
    }

    /// Run a completion through the category fallback chain.
    /// `preferred` is tried first when given (the per-conversation model switcher).
    /// Returns the completion plus the model that answered.
    pub async fn complete(
        &self,
        cfg: &AppConfig,
        category: ModelCategory,
        preferred: Option<ModelRef>,
        messages: &[Value],
        tools: &[ToolSpec],
        reasoning: Option<Value>,
        on_token: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<(Completion, ModelRef), LlmError> {
        let mut chain = Self::chain_for(cfg, category);
        if let Some(pref) = preferred {
            chain.retain(|m| !(m.provider == pref.provider && m.model == pref.model));
            chain.insert(0, pref);
        }
        if chain.is_empty() {
            return Err(LlmError::fatal(format!(
                "no models configured for category '{}'. Add one in Settings -> Routing.",
                category.as_str()
            )));
        }

        let mut errors: Vec<String> = Vec::new();
        for model_ref in chain {
            let client = self.client(model_ref.provider);
            let mut emitted = false;
            let mut last_error: Option<LlmError> = None;
            // A rate-limited model gets two short retries before falling back.
            for attempt in 0..3u32 {
                let mut token_cb = |delta: &str| {
                    if !delta.is_empty() {
                        emitted = true;
                        on_token(delta);
                    }
                };
                match client
                    .chat(&model_ref.model, messages, tools, reasoning.clone(), &mut token_cb)
                    .await
                {
                    Ok(done) => return Ok((done, model_ref)),
                    Err(err) => {
                        if emitted {
                            return Err(LlmError::fatal(format!(
                                "{} ({}) failed mid-stream: {}",
                                model_ref.model,
                                model_ref.provider.label(),
                                err.message
                            )));
                        }
                        let retryable = err.retryable;
                        last_error = Some(err);
                        if retryable && attempt < 2 {
                            tokio::time::sleep(std::time::Duration::from_millis(
                                800 * (attempt as u64 + 1),
                            ))
                            .await;
                            continue;
                        }
                        break;
                    }
                }
            }
            if let Some(err) = last_error {
                errors.push(format!(
                    "{} ({}): {}",
                    model_ref.model,
                    model_ref.provider.label(),
                    err.message
                ));
            }
        }

        Err(LlmError::fatal(format!(
            "all models in category '{}' failed: {}",
            category.as_str(),
            errors.join(" | ")
        )))
    }

    /// Single-shot completion with no tools; used by planner, summarizer, and memory extraction.
    pub async fn complete_simple(
        &self,
        cfg: &AppConfig,
        category: ModelCategory,
        system: &str,
        user: &str,
    ) -> Result<String, LlmError> {
        let messages = vec![
            serde_json::json!({ "role": "system", "content": system }),
            serde_json::json!({ "role": "user", "content": user }),
        ];
        let mut sink = |_d: &str| {};
        let (done, _) = self
            .complete(cfg, category, None, &messages, &[], None, &mut sink)
            .await?;
        Ok(done.text)
    }

    pub async fn list_models(&self) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        for (kind, client) in [
            (ProviderKind::OpenRouter, self.client(ProviderKind::OpenRouter)),
            (ProviderKind::LmStudio, self.client(ProviderKind::LmStudio)),
        ] {
            match client.list_models().await {
                Ok(models) => {
                    for m in models {
                        out.push(serde_json::json!({ "provider": kind.label(), "id": m }));
                    }
                }
                Err(err) => out.push(serde_json::json!({
                    "provider": kind.label(),
                    "error": err.message,
                })),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_falls_back_to_chat() {
        let mut cfg = AppConfig::default();
        cfg.routing.chat = vec!["openai/gpt-4o-mini".into()];
        cfg.routing.coding = vec!["lmstudio:qwen-coder".into()];
        let coding = Router::chain_for(&cfg, ModelCategory::Coding);
        assert_eq!(coding.len(), 1);
        assert_eq!(coding[0].provider, ProviderKind::LmStudio);
        assert_eq!(coding[0].model, "qwen-coder");

        let vision = Router::chain_for(&cfg, ModelCategory::Vision);
        assert_eq!(vision.len(), 1);
        assert_eq!(vision[0].provider, ProviderKind::OpenRouter);
        assert_eq!(vision[0].model, "openai/gpt-4o-mini");
    }
}
