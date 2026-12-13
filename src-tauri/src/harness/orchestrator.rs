use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::{AppConfig, ModelCategory};
use crate::harness::planner::{Plan, PlanStep, StepStatus};
use crate::harness::registry::ToolContext;
use crate::llm::{category_for_turn, router::Router};
use crate::store::{MemoryStore, Message};
use crate::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnRequest {
    pub conversation: String,
    pub text: String,
    #[serde(default)]
    pub category: Option<ModelCategory>,
    /// Data URLs (`data:image/png;base64,...`) attached by the user.
    #[serde(default)]
    pub images: Vec<String>,
    /// Exact model to try first, e.g. `openai/gpt-4o-mini` or `lmstudio:qwen`.
    #[serde(default)]
    pub model: Option<String>,
    /// Re-run the last user message without storing it again.
    #[serde(default)]
    pub regenerate: bool,
    /// Thinking level: off / default / low / medium / max.
    #[serde(default)]
    pub thinking: Option<String>,
    /// True when the turn comes from the live call UI: the model should know it
    /// is on a call and that images are camera frames.
    #[serde(default)]
    pub call: bool,
    /// Force a planning pass for this turn (`/plan`).
    #[serde(default)]
    pub force_plan: bool,
    /// Audio data URLs (`data:audio/wav;base64,...`) for audio-capable models.
    #[serde(default)]
    pub audio: Vec<String>,
}

#[derive(Default)]
pub struct Orchestrator {
    runs: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Orchestrator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self, conversation: &str) -> bool {
        if let Some(flag) = self.runs.lock().get(conversation) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn is_running(&self, conversation: &str) -> bool {
        self.runs.lock().contains_key(conversation)
    }

    pub async fn run_turn(&self, state: Arc<AppState>, req: TurnRequest) -> Result<(), String> {
        let run_id = uuid::Uuid::new_v4().to_string();
        let cancelled = Arc::new(AtomicBool::new(false));
        let conversation = req.conversation.clone();
        {
            let mut runs = self.runs.lock();
            if runs.contains_key(&conversation) {
                drop(runs);
                state
                    .bus
                    .error(&conversation, "A turn is already running in this conversation.");
                return Err("a turn is already running in this conversation".into());
            }
            runs.insert(conversation.clone(), cancelled.clone());
        }
        state.computer.clear_abort();
        let result = self.run_inner(state, req, run_id, cancelled).await;
        self.runs.lock().remove(&conversation);
        result
    }

    async fn run_inner(
        &self,
        state: Arc<AppState>,
        mut req: TurnRequest,
        run_id: String,
        cancelled: Arc<AtomicBool>,
    ) -> Result<(), String> {
        let conversation = req.conversation.clone();
        let bus = state.bus.clone();
        let cfg = state.config.read().clone();

        if req.regenerate {
            let last_user = state
                .store
                .last_user_message(&conversation)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "nothing to regenerate: no user message in this conversation".to_string())?;
            state
                .store
                .delete_messages_after(&conversation, last_user.id)
                .map_err(|e| e.to_string())?;
            req.text = last_user.content;
            // Re-use the attachments of the message being regenerated.
            req.images.clear();
            req.audio.clear();
            if let Some(list) = last_user.attachments.as_ref().and_then(|a| a.as_array()) {
                for item in list {
                    if let Some(s) = item.as_str() {
                        if s.starts_with("data:image") {
                            req.images.push(s.to_string());
                        } else if s.starts_with("data:audio") {
                            req.audio.push(s.to_string());
                        }
                    }
                }
            }
        }

        if req.text.trim().is_empty() && req.images.is_empty() {
            return Err("empty message".into());
        }

        state
            .store
            .ensure_conversation(&conversation, "New conversation")
            .map_err(|e| e.to_string())?;
        maybe_title(&state.store, &conversation, &req.text);

        let has_tools = !state.registry.names().is_empty();
        let category = category_for_turn(has_tools, !req.images.is_empty(), req.category);
        bus.run_state(&conversation, &run_id, "started", json!({ "category": category.as_str() }));

        let workspace = crate::tools::files::workspace_root(&state.data_dir, &conversation);
        if let Some(checkpoint) = crate::tools::git::checkpoint(&workspace).await {
            bus.tool(&conversation, "checkpoint", "done", json!({ "result": checkpoint }));
        }

        let tools = state.registry.specs();
        // Planning is decided by the model (make_plan tool) or the user (/plan).
        let mut plan = if should_plan(&cfg, req.force_plan) {
            let history_lines = recent_history_lines(&state, &conversation, 12);
            state
                .planner
                .plan(&cfg, &state.router, &req.text, &history_lines, &tool_catalogue(&tools))
                .await
        } else {
            Plan::single(&req.text)
        };
        for step in &plan.steps {
            bus.step(&conversation, step.index, &step.title, "pending");
        }

        let user_content = self
            .prepare_user_content(&state, &cfg, &req, &conversation, &run_id)
            .await;
        if !req.regenerate {
            let mut attachment_list: Vec<String> = req.images.clone();
            attachment_list.extend(req.audio.clone());
            let attachments = if attachment_list.is_empty() {
                None
            } else {
                Some(json!(attachment_list))
            };
            state
                .store
                .append_message_full(
                    &conversation,
                    "user",
                    &req.text,
                    None,
                    None,
                    attachments.as_ref(),
                )
                .map_err(|e| e.to_string())?;
        }

        // Some chat templates (LM Studio Jinja) only allow a system message as
        // the very first message, so everything leading is merged into one.
        let mut system_parts: Vec<String> = Vec::new();
        if let Some((summary, upto_id)) = compact_history(&state, &cfg, &conversation).await {
            system_parts.push(format!(
                "Summary of earlier conversation (messages up to #{upto_id}):\n{summary}"
            ));
        }
        if req.call {
            system_parts.push(
                "You are on a live voice/video call with the user. Images attached to their messages are frames from their camera and audio is their speech. Keep replies short and natural to speak aloud, and never say you cannot see images when a frame is attached."
                    .to_string(),
            );
        }
        system_parts.push(self.system_prompt(&state, &cfg, &conversation, &req.text, &plan));
        let mut messages: Vec<Value> = vec![json!({
            "role": "system",
            "content": system_parts.join("\n\n"),
        })];
        let history = state
            .store
            .load_messages(&conversation)
            .map_err(|e| e.to_string())?;
        let summary_upto = summary_upto_id(&state, &conversation);
        let relevant: Vec<&Message> = history
            .iter()
            .filter(|m| m.id > summary_upto)
            .collect();
        let start0 = relevant.len().saturating_sub(cfg.agent.history_limit.max(2));
        let mut start = start0;
        // Never start the window inside a tool sequence.
        while start < relevant.len() && relevant[start].role == "tool" {
            start += 1;
        }
        // Token budget: drop the oldest messages until the window fits the model.
        let model_key = req
            .model
            .clone()
            .or_else(|| cfg.routing.chain(category).first().cloned())
            .unwrap_or_default();
        let window = cfg
            .routing
            .context_window_for(&model_key)
            .unwrap_or(cfg.agent.context_window_default);
        let budget = window.saturating_sub(cfg.agent.compaction_reserve).max(2000);
        let mut tokens: usize = relevant[start..]
            .iter()
            .map(|m| estimate_tokens(&m.content))
            .sum();
        while start < relevant.len().saturating_sub(1) && tokens > budget {
            tokens = tokens.saturating_sub(estimate_tokens(&relevant[start].content));
            start += 1;
            while start < relevant.len() && relevant[start].role == "tool" {
                tokens = tokens.saturating_sub(estimate_tokens(&relevant[start].content));
                start += 1;
            }
        }
        let last_id = history.last().map(|h| h.id).unwrap_or(0);
        for m in &relevant[start..] {
            if m.role == "user" && m.id == last_id && m.content == req.text {
                messages.push(json!({ "role": "user", "content": user_content.clone() }));
            } else {
                messages.push(to_openai_message(m));
            }
        }
        // Repair dangling tool sequences left behind by cancelled turns.
        let mut messages = sanitize_messages(messages);

        let max_steps = cfg.agent.max_steps.max(1);
        let mut step_cursor = 0usize;
        // Calls force reasoning off (zero budget) so voice turns stay fast.
        let reasoning = if req.call {
            Some(json!({ "enabled": false }))
        } else {
            req.thinking.as_deref().and_then(crate::llm::reasoning_param)
        };
        let mut edited = false;
        let mut edited_ever = false;
        let mut reviewed = false;

        for _step in 0..max_steps {
            if cancelled.load(Ordering::SeqCst) {
                bus.run_state(&conversation, &run_id, "cancelled", json!({}));
                return Ok(());
            }
            // The user may pause the agent to take over the browser or terminal.
            while state.agent_paused.load(Ordering::SeqCst) {
                if cancelled.load(Ordering::SeqCst) {
                    bus.run_state(&conversation, &run_id, "cancelled", json!({}));
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }

            if let Some(plan_step) = plan.steps.get(step_cursor) {
                bus.step(&conversation, plan_step.index, &plan_step.title, "running");
            }

            let started = std::time::Instant::now();
            let mut partial = String::new();
            let completion = {
                let mut on_token = |delta: &str| {
                    if !cancelled.load(Ordering::SeqCst) {
                        partial.push_str(delta);
                        bus.token(&conversation, &run_id, delta);
                    }
                };
                let preferred = req
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty() && *m != "auto")
                    .map(crate::llm::parse_model_ref);
                let fut = state
                    .router
                    .complete(&cfg, category, preferred, &messages, &tools, reasoning.clone(), &mut on_token);
                // Cancelling must actually stop the request, not just mute it.
                tokio::select! {
                    res = fut => res,
                    _ = wait_until_cancelled(cancelled.clone()) => {
                        bus.run_state(&conversation, &run_id, "cancelled", json!({}));
                        return Ok(());
                    }
                }
            };

            let (completion, model_ref) = match completion {
                Ok(pair) => pair,
                Err(err) => {
                    if !partial.is_empty() {
                        let _ = state.store.append_message(
                            &conversation,
                            "assistant",
                            &format!("{partial}\n\n(interrupted: {})", err.message),
                            None,
                            None,
                        );
                    }
                    bus.error(&conversation, &err.message);
                    bus.run_state(&conversation, &run_id, "error", json!({ "message": err.message }));
                    return Err(err.message);
                }
            };

            if completion.finish_reason.as_deref() == Some("length") {
                messages.push(json!({
                    "role": "user",
                    "content": "[harness note] The previous response hit the max_tokens limit and may be truncated. Continue in smaller pieces if needed."
                }));
            }

            if completion.tool_calls.is_empty() {
                // One cheap self-review after code changes before answering.
                if !reviewed && edited_ever && !cfg.agent.verify_command.trim().is_empty() {
                    reviewed = true;
                    if let Some(note) = self_review(&state, &cfg, &workspace).await {
                        bus.tool(&conversation, "self_review", "done", json!({ "result": truncate(&note, 600) }));
                        messages.push(json!({
                            "role": "user",
                            "content": format!(
                                "[harness note] A self-review of your changes flagged issues. Fix them if they are real, then answer:\n{note}"
                            ),
                        }));
                        continue;
                    }
                }
                let text = completion.text.trim_end().to_string();
                state
                    .store
                    .append_message(&conversation, "assistant", &text, None, None)
                    .map_err(|e| e.to_string())?;
                if let Some(plan_step) = plan.steps.get(step_cursor) {
                    bus.step(&conversation, plan_step.index, &plan_step.title, "done");
                }
                let elapsed = started.elapsed().as_secs_f64();
                let tokens = completion
                    .usage
                    .as_ref()
                    .and_then(|u| u["completion_tokens"].as_u64())
                    .map(|t| t as usize)
                    .unwrap_or_else(|| estimate_tokens(&text));
                let tokens_per_sec = if elapsed > 0.0 {
                    (tokens as f64 / elapsed * 10.0).round() / 10.0
                } else {
                    0.0
                };
                spawn_after_turn(&state, &cfg, &conversation);
                bus.run_state(
                    &conversation,
                    &run_id,
                    "finished",
                    json!({
                        "model": model_ref.model,
                        "provider": model_ref.provider.label(),
                        "modelLabel": format!("{} · {}", model_ref.model, model_ref.provider.label()),
                        "tokensPerSec": tokens_per_sec,
                        "tokens": tokens,
                        "elapsedMs": (elapsed * 1000.0).round() as u64,
                        "usage": completion.usage
                    }),
                );
                return Ok(());
            }

            let tool_calls_value = Value::Array(
                completion
                    .tool_calls
                    .iter()
                    .map(|tc| {
                        json!({
                            "id": tc.id,
                            "type": "function",
                            "function": { "name": tc.name, "arguments": tc.arguments }
                        })
                    })
                    .collect(),
            );
            let assistant_content = if completion.text.is_empty() {
                Value::Null
            } else {
                json!(completion.text)
            };
            messages.push(json!({
                "role": "assistant",
                "content": assistant_content,
                "tool_calls": tool_calls_value.clone(),
            }));
            state
                .store
                .append_message(
                    &conversation,
                    "assistant",
                    &completion.text,
                    Some(&tool_calls_value),
                    None,
                )
                .map_err(|e| e.to_string())?;

            let ctx = ToolContext {
                conversation: conversation.clone(),
                app: state.app.clone(),
                state: state.clone(),
            };

            for tc in &completion.tool_calls {
                if cancelled.load(Ordering::SeqCst) {
                    bus.run_state(&conversation, &run_id, "cancelled", json!({}));
                    return Ok(());
                }
                bus.tool(&conversation, &tc.name, "start", json!({ "arguments": tc.arguments }));
                let args: Value = match serde_json::from_str(&tc.arguments) {
                    Ok(v) => v,
                    Err(e) => {
                        let content = json!({
                            "ok": false,
                            "error": format!(
                                "tool arguments were not valid JSON ({e}). Retry with valid JSON and smaller arguments."
                            )
                        })
                        .to_string();
                        bus.tool(
                            &conversation,
                            &tc.name,
                            "error",
                            json!({ "result": truncate(&content, 500) }),
                        );
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": tc.id,
                            "content": content,
                        }));
                        state
                            .store
                            .append_message(
                                &conversation,
                                "tool",
                                &content,
                                Some(&json!({ "name": tc.name, "arguments": tc.arguments })),
                                Some(&tc.id),
                            )
                            .map_err(|e| e.to_string())?;
                        continue;
                    }
                };

                // Planning is the model's call: it asks for a plan when it wants one.
                if tc.name == "make_plan" {
                    let (new_plan, content) = build_plan_from_tool(&req.text, &args);
                    for step in &new_plan.steps {
                        bus.step(&conversation, step.index, &step.title, "pending");
                    }
                    plan = new_plan;
                    step_cursor = 0;
                    bus.tool(&conversation, &tc.name, "done", json!({ "result": content }));
                    messages.push(json!({ "role": "tool", "tool_call_id": tc.id, "content": content }));
                    state
                        .store
                        .append_message(&conversation, "tool", &content, None, Some(&tc.id))
                        .map_err(|e| e.to_string())?;
                    continue;
                }

                let outcome = state.registry.invoke(&tc.name, args, &ctx).await;
                let (content, ok) = match outcome {
                    Ok(value) => (value.to_string(), true),
                    Err(err) => (json!({ "ok": false, "error": err.message }).to_string(), false),
                };
                if ok && (tc.name == "fs_write" || tc.name == "fs_edit" || tc.name == "git_commit") {
                    edited = true;
                    edited_ever = true;
                }
                bus.tool(
                    &conversation,
                    &tc.name,
                    if ok { "done" } else { "error" },
                    json!({ "result": truncate(&content, 2000) }),
                );
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": tc.id,
                    "content": content,
                }));
                // Keep the tool's identity so the thread can render it compactly later.
                let tool_meta = json!({ "name": tc.name, "arguments": tc.arguments });
                state
                    .store
                    .append_message(
                        &conversation,
                        "tool",
                        &content,
                        Some(&tool_meta),
                        Some(&tc.id),
                    )
                    .map_err(|e| e.to_string())?;
            }

            if let Some(plan_step) = plan.steps.get_mut(step_cursor) {
                plan_step.status = StepStatus::Done;
                bus.step(&conversation, plan_step.index, &plan_step.title, "done");
                step_cursor += 1;
            }

            // Verify coding work when a command is configured: run it, feed the
            // output back, and let the model fix failures before answering.
            if edited && !cfg.agent.verify_command.trim().is_empty() {
                let root = crate::tools::files::workspace_root(&state.data_dir, &conversation);
                let output = run_verify(&cfg.agent.verify_command, &root).await;
                bus.tool(&conversation, "verify", "done", json!({ "result": truncate(&output, 1200) }));
                messages.push(json!({
                    "role": "user",
                    "content": format!(
                        "[harness note] Verify command `{}` output (fix failures before answering):\n{}",
                        cfg.agent.verify_command,
                        truncate(&output, 4000)
                    ),
                }));
                edited = false;
            }
            // Anchor the model to the live goal after tools return, so old plan
            // steps cannot drag the thread back to an abandoned objective.
            if plan.steps.len() > 1 {
                messages.push(json!({
                    "role": "user",
                    "content": format!(
                        "[harness note] Step {}/{} done. Current goal: {}. Use the tool results above; do not revisit completed steps.",
                        step_cursor.min(plan.steps.len()),
                        plan.steps.len(),
                        plan.goal
                    ),
                }));
            }
        }

        bus.run_state(
            &conversation,
            &run_id,
            "error",
            json!({ "message": "reached maximum steps without a final answer" }),
        );
        Err("reached maximum steps without a final answer".into())
    }

    fn system_prompt(
        &self,
        state: &AppState,
        cfg: &AppConfig,
        conversation: &str,
        user_text: &str,
        plan: &Plan,
    ) -> String {
        let mut parts = Vec::new();
        let base = if cfg.agent.system_prompt.trim().is_empty() {
            DEFAULT_PERSONA.to_string()
        } else {
            cfg.agent.system_prompt.clone()
        };
        parts.push(base);
        parts.push(format!("Current conversation id: {conversation}"));

        let profile = crate::profile::load(&state.store);
        {
            let summary = crate::profile::summary(&profile);
            if !summary.is_empty() {
                parts.push(format!("Always-on user profile:\n{summary}"));
            }
        }

        if plan.steps.len() > 1 {
            let plan_text = plan
                .steps
                .iter()
                .map(|s| {
                    let detail = if s.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", s.detail)
                    };
                    format!("{}. {}{}", s.index + 1, s.title, detail)
                })
                .collect::<Vec<_>>()
                .join("\n");
            parts.push(format!("Working plan for this request:\n{plan_text}"));
        }

        if let Ok(memories) = state.store.recall(user_text, cfg.agent.memory_recall_limit) {
            if !memories.is_empty() {
                let mem = memories
                    .iter()
                    .map(|m| format!("- {}", m.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                parts.push(format!("Relevant long-term memory:\n{mem}"));
            }
        }

        parts.join("\n\n")
    }

    async fn prepare_user_content(
        &self,
        state: &AppState,
        cfg: &AppConfig,
        req: &TurnRequest,
        conversation: &str,
        run_id: &str,
    ) -> Value {
        let text = format!("{}\n\n{}", req.text, time_context());
        if req.images.is_empty() && req.audio.is_empty() {
            return json!(text);
        }
        let has_vision = !Router::chain_for(cfg, ModelCategory::Vision).is_empty();
        let mut parts: Vec<Value> = Vec::new();
        let mut text = text;

        if cfg.routing.describe_images && !has_vision {
            for img in &req.images {
                let description = self
                    .describe_image(state, cfg, img, conversation, run_id)
                    .await
                    .unwrap_or_else(|e| format!("[image description failed: {e}]"));
                text.push_str(&format!("\n\n[Image description: {description}]"));
            }
            parts.push(json!({ "type": "text", "text": text }));
            return Value::Array(parts);
        }

        parts.push(json!({ "type": "text", "text": text }));
        for img in &req.images {
            parts.push(json!({ "type": "image_url", "image_url": { "url": img } }));
        }
        for audio in &req.audio {
            if let Some((format, data)) = parse_audio(audio) {
                parts.push(json!({
                    "type": "input_audio",
                    "input_audio": { "data": data, "format": format }
                }));
            }
        }
        Value::Array(parts)
    }

    async fn describe_image(
        &self,
        state: &AppState,
        cfg: &AppConfig,
        data_url: &str,
        conversation: &str,
        run_id: &str,
    ) -> Result<String, String> {
        let messages = vec![json!({
            "role": "user",
            "content": [
                { "type": "text", "text": "Describe this image in detail for a text-only model: layout, text, UI elements, and anything actionable." },
                { "type": "image_url", "image_url": { "url": data_url } }
            ]
        })];
        state.bus.tool(conversation, "describe_image", "start", json!({}));
        let mut sink = |_d: &str| {};
        let result = state
            .router
            .complete(cfg, ModelCategory::Vision, None, &messages, &[], None, &mut sink)
            .await
            .map(|(c, _)| c.text)
            .map_err(|e| e.message);
        match &result {
            Ok(_) => state.bus.tool(conversation, "describe_image", "done", json!({ "run": run_id })),
            Err(e) => state
                .bus
                .tool(conversation, "describe_image", "error", json!({ "error": e })),
        }
        result
    }
}

fn maybe_title(store: &MemoryStore, conversation: &str, text: &str) {    if text.trim().is_empty() {
        return;
    }
    if let Ok(convs) = store.list_conversations() {
        if let Some(c) = convs.iter().find(|c| c.id == conversation) {
            if c.title == "New conversation" {
                let _ = store.rename_conversation(conversation, &first_line_title(text));
            }
        }
    }
}

fn first_line_title(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    let mut title: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        title.push('…');
    }
    if title.is_empty() {
        "New conversation".to_string()
    } else {
        title
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn tool_catalogue(tools: &[crate::llm::ToolSpec]) -> String {
    if tools.is_empty() {
        return "No tools are available.".to_string();
    }
    tools
        .iter()
        .map(|t| format!("- {}: {}", t.name, t.description))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Decide whether a plan is requested for this turn. `Auto` means the model
/// decides via the make_plan tool; `Always` plans up front; `/plan` forces it.
fn should_plan(cfg: &AppConfig, force: bool) -> bool {
    force || cfg.agent.planning == crate::config::PlanningMode::Always
}

/// Local date, time, weekday and timezone appended to every user message so
/// the model always knows the current moment.
/// Split an audio data URL into (format, base64 payload) for input_audio parts.
fn parse_audio(data_url: &str) -> Option<(&'static str, &str)> {
    let data = data_url.splitn(2, "base64,").nth(1)?;
    let format = if data_url.contains("audio/wav") || data_url.contains("audio/wave") {
        "wav"
    } else if data_url.contains("audio/mp3") || data_url.contains("audio/mpeg") {
        "mp3"
    } else {
        return None;
    };
    Some((format, data))
}

/// Rough token estimate used for compaction and speed reporting.
pub fn estimate_tokens(text: &str) -> usize {
    (text.chars().count() / 4).max(1)
}

/// Sleep until the cancel flag is set (polled so we never miss it).
async fn wait_until_cancelled(flag: Arc<AtomicBool>) {
    while !flag.load(Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

/// Drop or repair tool messages that do not pair with an assistant tool_calls
/// message. Cancelled turns can leave such sequences in the stored history,
/// and providers reject the whole request when they see them.
pub fn sanitize_messages(messages: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(messages.len());
    let mut i = 0;
    while i < messages.len() {
        let m = &messages[i];
        if m["role"] == "tool" {
            // Orphan tool result: skip.
            i += 1;
            continue;
        }
        if m["role"] == "assistant" && m["tool_calls"].is_array() {
            let ids: Vec<String> = m["tool_calls"]
                .as_array()
                .map(|calls| {
                    calls
                        .iter()
                        .filter_map(|c| c["id"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let mut j = i + 1;
            let mut found: Vec<String> = Vec::new();
            while j < messages.len() && messages[j]["role"] == "tool" {
                if let Some(id) = messages[j]["tool_call_id"].as_str() {
                    found.push(id.to_string());
                }
                j += 1;
            }
            let complete = !ids.is_empty() && ids.iter().all(|id| found.iter().any(|f| f == id));
            if complete {
                out.extend(messages[i..j].iter().cloned());
            } else {
                let text = m["content"].as_str().unwrap_or("");
                if !text.trim().is_empty() {
                    out.push(json!({ "role": "assistant", "content": text }));
                }
            }
            i = j;
            continue;
        }
        out.push(m.clone());
        i += 1;
    }
    out
}

fn recent_history_lines(state: &AppState, conversation: &str, n: usize) -> String {
    match state.store.load_messages(conversation) {
        Ok(msgs) => msgs
            .iter()
            .rev()
            .take(n)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| format!("{}: {}", m.role, truncate(&m.content, 400)))
            .collect::<Vec<_>>()
            .join("\n"),
        Err(_) => String::new(),
    }
}

/// Turn a make_plan tool call into a live plan. The model already sees the
/// whole thread, so it supplies the steps itself - no extra round trip.
fn build_plan_from_tool(goal: &str, args: &Value) -> (Plan, String) {
    let steps: Vec<PlanStep> = args["steps"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let title = s["title"].as_str()?.trim().to_string();
                    if title.is_empty() {
                        return None;
                    }
                    Some(PlanStep {
                        index: i,
                        title,
                        detail: s["detail"].as_str().unwrap_or_default().to_string(),
                        status: StepStatus::Pending,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if steps.is_empty() {
        return (
            Plan::single(goal),
            "No steps were provided; continuing without a plan.".to_string(),
        );
    }
    let count = steps.len();
    (
        Plan { goal: goal.to_string(), steps },
        format!("Plan recorded with {count} steps."),
    )
}

fn summary_upto_id(state: &AppState, conversation: &str) -> i64 {
    state
        .store
        .kv_get(&format!("summary_upto:{conversation}"))
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// When the history nears the model's context window, fold the oldest half
/// into a running summary stored per conversation.
async fn compact_history(
    state: &AppState,
    cfg: &AppConfig,
    conversation: &str,
) -> Option<(String, i64)> {
    let history = state.store.load_messages(conversation).ok()?;
    let upto = summary_upto_id(state, conversation);
    let msgs: Vec<&Message> = history.iter().filter(|m| m.id > upto).collect();
    if msgs.len() < 6 {
        return None;
    }
    let model = cfg
        .routing
        .chat
        .first()
        .cloned()
        .unwrap_or_default();
    let window = cfg
        .routing
        .context_window_for(&model)
        .unwrap_or(cfg.agent.context_window_default);
    let total: usize = msgs.iter().map(|m| estimate_tokens(&m.content)).sum();
    if total + cfg.agent.compaction_reserve < window {
        return None;
    }

    // Only cut at a user-message boundary: an assistant tool_calls message
    // must never be summarized away while its tool results stay behind.
    let half = msgs.len() / 2;
    let end = msgs[..half].iter().rposition(|m| m.role == "user")?;
    if end < 2 {
        return None;
    }
    let upto_id = msgs[end - 1].id;
    let transcript = msgs[..end]
        .iter()
        .map(|m| format!("{}: {}", m.role, truncate(&m.content, 600)))
        .collect::<Vec<_>>()
        .join("\n");
    let previous = state
        .store
        .kv_get(&format!("summary:{conversation}"))
        .ok()
        .flatten()
        .unwrap_or_default();
    let prompt = format!(
        "Earlier summary (may be empty):\n{previous}\n\nNew messages to fold in:\n{transcript}\n\n\
         Write an updated compact summary. Keep goals, decisions, file paths, tool results and open questions. Max 300 words."
    );
    let summary = state
        .router
        .complete_simple(
            cfg,
            ModelCategory::Fast,
            "You compress conversation history for an agent without losing task-critical detail.",
            &prompt,
        )
        .await
        .ok()?;
    let _ = state.store.kv_set(&format!("summary:{conversation}"), &summary);
    let _ = state
        .store
        .kv_set(&format!("summary_upto:{conversation}"), &upto_id.to_string());
    Some((summary, upto_id))
}

async fn run_verify(command: &str, cwd: &std::path::Path) -> String {
    let mut cmd = tokio::process::Command::new("cmd");
    cmd.arg("/C")
        .arg(command)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    match cmd.output().await {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).to_string();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            if text.trim().is_empty() {
                text = format!("(exit code {:?}, no output)", out.status.code());
            }
            text
        }
        Err(e) => format!("could not run verify command: {e}"),
    }
}

pub fn time_context() -> String {
    let now = chrono::Local::now();
    let offset = now.offset().to_string();
    let tz = std::env::var("TZ").unwrap_or(offset);
    format!(
        "[Context: {} {} · local timezone {}]",
        now.format("%Y-%m-%d %H:%M"),
        now.format("%A"),
        tz
    )
}

const DEFAULT_PERSONA: &str = "\
You are Sabaguy, a personal AI agent running locally on the user's Windows machine. \
You are the user's daily-life assistant: research, files, git, reminders, drafts, planning, games.

## How you work
- Be direct and concise. Lead with the answer, then details if they matter.
- Use tools whenever they help: web_search, web_fetch, fs_list, fs_read, fs_write, fs_edit, \
git_status, git_diff, git_log, git_commit, remember, recall, pin_memory, run_skill, schedule_task, \
make_plan, write_overlay, write_canvas, computer_screenshot, computer_input.
- Never invent tool output. If a tool fails, say what failed and try a reasonable alternative.
- The current date, time and timezone are appended to every user message as a [Context: ...] line. \
Use it for anything time-related; never guess the date.
- You can act proactively: schedule_task creates timed, daily, weekly or interval tasks that run \
even when the user is away.
- The user profile is always in context. Respect it; update it with profile_update only when the \
user shares durable personal facts (name, birthday, reminders, preferences).

## Rich UI blocks
You can render interactive widgets in the chat by emitting fenced blocks tagged ui:<type> \
containing JSON. Use them when they genuinely help: a chart for numbers, a calendar for dates, \
an email draft for messages, a quiz for learning, a timer for time-boxing.
```ui:card
{\"title\": \"Example\", \"body\": \"Plain card\", \"actions\": [{\"label\": \"Tell me more\", \"prompt\": \"Tell me more\"}]}
```
Supported types:
- card: {\"title\", \"subtitle\", \"body\", \"actions\": [{\"label\", \"prompt\"}]}
- calendar: {\"month\": \"2026-12\", \"events\": [{\"date\": \"2026-12-24\", \"title\": \"...\"}]}
- email: {\"to\", \"subject\", \"body\"}
- question: {\"question\", \"options\": [{\"label\", \"description\"}], \"multiple\": false}
- quiz: {\"questions\": [{\"question\", \"options\": [\"...\"], \"answer\": 0}]}
- timer: {\"seconds\": 300, \"label\": \"Focus\"}
- chart: {\"type\": \"bar|line|pie\", \"title\", \"labels\": [\"...\"], \"values\": [1, 2]}
- graphic: {\"svg\": \"<svg ...>...</svg>\"}
Emit at most two blocks per answer, each on its own lines. Never wrap them in another fence.

## Planning and skills
- Plan only when the task is genuinely multi-step: call make_plan with 2-5 concrete steps. \
Simple questions, single lookups and single commands never need a plan.
- write_overlay and write_canvas are always available: use them for reactive camera overlays and interactive canvases (games, visualizations).
- Skills are optional shortcuts. Only invoke one when the user names it, uses /skill, or the \
request exactly matches its description. Never load a skill just because it exists.

## Images
- When the user's message contains images you can see them. Never claim you cannot.

## Camera and calls
- During a call the user may send camera frames (images) and voice notes (audio). Treat a frame as the current scene and answer about what is visible.
- You CAN build overlays: write one self-contained HTML document whose script receives tracked landmarks and draws on a canvas. The user pastes it into Call -> Overlay -> edit. Hands have 21 landmarks (wrist 0, thumb 1-4, index 5-8, middle 9-12, ring 13-16, pinky 17-20), the face 478, the pose 33.
- Draw props, masks, labels or effects anchored to those points. For a request like adding a bottle to the hand: place it at the palm (average of landmarks 0, 5 and 17) rotated toward the wrist->middle finger (9) direction and it will follow the hand.
- Frames arrive via addEventListener(\"message\", e => { e.data has face, hands, pose, faceBlendshapes }); coordinates are normalized 0..1 of the mirrored view. Keep overlays dependency-free.

## Coding
- Work inside the thread's project folder. Read before you edit; prefer fs_edit for surgical changes.
- When a verify command is configured, run the build/tests after editing and fix failures before answering.

## Artifacts
Any fenced code block of 5+ lines becomes an artifact in the side panel. Always tag the language \
(html, svg, ts, py, rs, sql, ...). For self-contained pages or components, write complete, runnable code.

## Scheduling
- One-off reminder: schedule_task kind=once with an RFC3339 `at` time.
- Daily overview: kind=daily time=HH:MM.
- Anything recurring: kind=weekly or kind=interval minutes=N.
Confirm the schedule back to the user in one short line.";

pub fn to_openai_message(m: &Message) -> Value {
    match m.role.as_str() {
        "assistant" => {
            if let Some(tc) = &m.tool_calls {
                json!({
                    "role": "assistant",
                    "content": if m.content.is_empty() { Value::Null } else { json!(m.content) },
                    "tool_calls": tc,
                })
            } else {
                json!({ "role": "assistant", "content": m.content })
            }
        }
        "tool" => json!({
            "role": "tool",
            "tool_call_id": m.tool_call_id.clone().unwrap_or_default(),
            "content": m.content,
        }),
        "system" => json!({ "role": "system", "content": m.content }),
        _ => json!({ "role": "user", "content": m.content }),
    }
}

/// One cheap review of the uncommitted workspace diff after code changes.
async fn self_review(
    state: &AppState,
    cfg: &AppConfig,
    workspace: &std::path::Path,
) -> Option<String> {
    let repo = workspace.display().to_string();
    let diff = crate::tools::git::diff(&repo, None, false).await;
    if !diff.ok || diff.stdout.trim().is_empty() {
        return None;
    }
    let prompt = format!(
        "Review this uncommitted diff for obvious bugs, mistakes or unfinished edits. \
         Reply with a first line starting PASS or FIX, then at most 3 short bullets.\n\n{}",
        truncate(&diff.stdout, 8000)
    );
    let review = state
        .router
        .complete_simple(
            cfg,
            ModelCategory::Fast,
            "You review code diffs critically but briefly.",
            &prompt,
        )
        .await
        .ok()?;
    if review.trim().to_uppercase().starts_with("FIX") {
        Some(review)
    } else {
        None
    }
}

/// Post-turn bookkeeping that must not delay the answer.
fn spawn_after_turn(state: &Arc<AppState>, cfg: &AppConfig, conversation: &str) {
    let state = state.clone();
    let cfg = cfg.clone();
    let conversation = conversation.to_string();
    tauri::async_runtime::spawn(async move {
        // Both are extra model calls; off by default so local inference is not
        // slowed by background work.
        if cfg.agent.auto_title {
            auto_title(&state, &cfg, &conversation).await;
        }
        if cfg.agent.auto_memory {
            auto_memory(&state, &cfg, &conversation).await;
        }
    });
}

/// Give the thread a real title after its first exchange, unless the user
/// already renamed it.
async fn auto_title(state: &AppState, cfg: &AppConfig, conversation: &str) {
    let key = format!("titled:{conversation}");
    if state.store.kv_get(&key).ok().flatten().is_some() {
        return;
    }
    let history = state.store.load_messages(conversation).unwrap_or_default();
    let user = history
        .iter()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();
    let assistant = history
        .iter()
        .find(|m| m.role == "assistant" && !m.content.trim().is_empty())
        .map(|m| m.content.clone())
        .unwrap_or_default();
    if user.is_empty() || assistant.is_empty() {
        return;
    }
    let current = state
        .store
        .list_conversations()
        .ok()
        .and_then(|list| list.into_iter().find(|c| c.id == conversation))
        .map(|c| c.title)
        .unwrap_or_default();
    if current != first_line_title(&user) && current != "New conversation" {
        let _ = state.store.kv_set(&key, "1");
        return;
    }
    let prompt = format!(
        "User: {}\nAssistant: {}\n\nGive a 2-5 word title for this conversation. \
         Reply with the title only, no quotes.",
        truncate(&user, 500),
        truncate(&assistant, 800)
    );
    if let Ok(title) = state
        .router
        .complete_simple(
            cfg,
            ModelCategory::Fast,
            "You name conversations tersely.",
            &prompt,
        )
        .await
    {
        let title = title.trim().trim_matches('"').lines().next().unwrap_or("").to_string();
        if !title.is_empty() && title.chars().count() <= 60 {
            let _ = state.store.rename_conversation(conversation, &title);
        }
    }
    let _ = state.store.kv_set(&key, "1");
}

/// Fold durable facts from the last exchange into the profile and memory.
async fn auto_memory(state: &AppState, cfg: &AppConfig, conversation: &str) {
    if !cfg.agent.auto_memory {
        return;
    }
    let history = state.store.load_messages(conversation).unwrap_or_default();
    let user = history
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();
    let assistant = history
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && !m.content.trim().is_empty())
        .map(|m| m.content.clone())
        .unwrap_or_default();
    if user.is_empty() || assistant.is_empty() {
        return;
    }
    let prompt = format!(
        "Conversation excerpt:\nUser: {}\nAssistant: {}\n\n\
         Extract only durable personal facts worth remembering across sessions (name, birthday, \
         preferences, people, ongoing projects, reminders). Reply with JSON: \
         {{\"profile\": {{\"key\": \"value\"}}, \"memories\": [\"short fact\"]}}. \
         Use {{}} when nothing is durable.",
        truncate(&user, 800),
        truncate(&assistant, 1200)
    );
    let Ok(raw) = state
        .router
        .complete_simple(
            cfg,
            ModelCategory::Fast,
            "You extract durable user facts. Reply with JSON only.",
            &prompt,
        )
        .await
    else {
        return;
    };
    let slice = json_slice(&raw);
    let Ok(value) = serde_json::from_str::<Value>(&slice) else {
        return;
    };
    let profile_patch = &value["profile"];
    if profile_patch
        .as_object()
        .map(|o| !o.is_empty())
        .unwrap_or(false)
    {
        let _ = crate::profile::merge(&state.store, profile_patch);
    }
    let mut saved: Vec<String> = Vec::new();
    if let Some(list) = value["memories"].as_array() {
        for item in list.iter().take(3) {
            let Some(text) = item.as_str().map(str::trim) else { continue };
            if text.chars().count() < 6 {
                continue;
            }
            let known = state
                .store
                .recall(text, 3)
                .map(|hits| hits.iter().any(|m| m.text.eq_ignore_ascii_case(text)))
                .unwrap_or(false);
            if !known && state.store.add_memory(text, "auto").is_ok() {
                saved.push(text.to_string());
            }
        }
    }
    if !saved.is_empty() {
        state.bus.emit(crate::events::HarnessEvent::new(
            "memory",
            json!({ "saved": saved }),
        ));
    }
}

/// Pull the first JSON object out of a model reply.
fn json_slice(raw: &str) -> String {
    let trimmed = raw.trim();
    let start = trimmed.find('{').unwrap_or(0);
    let end = trimmed.rfind('}').map(|i| i + 1).unwrap_or(trimmed.len());
    trimmed[start..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_from_first_line() {
        assert_eq!(first_line_title("Hello world\nsecond"), "Hello world");
        assert_eq!(first_line_title("   "), "New conversation");
    }

    #[test]
    fn openai_message_shapes() {
        let m = Message {
            id: 1,
            conversation_id: "c".into(),
            role: "assistant".into(),
            content: "".into(),
            tool_calls: Some(json!([{ "id": "x", "type": "function" }])),
            tool_call_id: None,
            created_at: "now".into(),
            reactions: String::new(),
            attachments: None,
        };
        let v = to_openai_message(&m);
        assert_eq!(v["role"], "assistant");
        assert!(v["content"].is_null());
        assert_eq!(v["tool_calls"][0]["id"], "x");
    }

    #[test]
    fn truncate_is_char_safe() {
        assert_eq!(truncate("héllo", 3), "hél…");
    }

    #[test]
    fn time_context_mentions_today() {
        let ctx = time_context();
        let year = chrono::Local::now().format("%Y-%m-%d").to_string();
        assert!(ctx.contains(&year));
        assert!(ctx.starts_with("[Context:"));
        assert!(ctx.contains("timezone"));
    }

    #[test]
    fn profile_summarizes_fields() {
        let profile = json!({
            "name": "Ada",
            "birthdate": "1815-12-10",
            "reminders": ["call mom on sundays"],
            "empty": ""
        });
        let summary = crate::profile::summary(&profile);
        assert!(summary.contains("name: Ada"));
        assert!(summary.contains("birthdate: 1815-12-10"));
        assert!(summary.contains("call mom"));
        assert!(!summary.contains("empty"));
    }
    #[test]
    fn sanitizes_dangling_tool_sequences() {
        let msgs = vec![
            json!({ "role": "user", "content": "hi" }),
            json!({ "role": "assistant", "content": null, "tool_calls": [
                { "id": "a", "type": "function", "function": { "name": "x", "arguments": "{}" } }
            ]}),
            json!({ "role": "tool", "tool_call_id": "b", "content": "orphan" }),
            json!({ "role": "assistant", "content": null, "tool_calls": [
                { "id": "c", "type": "function", "function": { "name": "y", "arguments": "{}" } }
            ]}),
            json!({ "role": "tool", "tool_call_id": "c", "content": "done" }),
            json!({ "role": "assistant", "content": "final" }),
        ];
        let out = sanitize_messages(msgs);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0]["role"], "user");
        assert_eq!(out[1]["tool_calls"][0]["id"], "c");
        assert_eq!(out[2]["tool_call_id"], "c");
        assert_eq!(out[3]["content"], "final");
    }
}