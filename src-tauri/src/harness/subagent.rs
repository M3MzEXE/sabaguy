//! Sub-agents: bounded child loops that do focused work (reading many files,
//! research) and return a summary without polluting the main thread.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::config::ModelCategory;
use crate::harness::registry::ToolContext;
use crate::AppState;

const SUBAGENT_SYSTEM: &str = "You are a focused sub-agent of Sabaguy. Complete the assigned task \
using the tools. Work efficiently, never ask questions (nobody will answer), and finish with a \
short report: what you found or did, plus concrete results (paths, facts, code).";

pub async fn run(
    state: Arc<AppState>,
    conversation: &str,
    task: &str,
    max_steps: usize,
) -> Result<String, String> {
    let cfg = state.config.read().clone();
    let tools: Vec<crate::llm::ToolSpec> = state
        .registry
        .specs()
        .into_iter()
        .filter(|t| t.name != "spawn_subagent")
        .collect();
    let mut messages: Vec<Value> = vec![
        json!({ "role": "system", "content": SUBAGENT_SYSTEM }),
        json!({ "role": "user", "content": task }),
    ];

    let ctx = ToolContext {
        conversation: conversation.to_string(),
        app: state.app.clone(),
        state: state.clone(),
    };

    for _ in 0..max_steps.max(1) {
        let mut sink = |_d: &str| {};
        let (completion, _) = state
            .router
            .complete(
                &cfg,
                ModelCategory::Agentic,
                None,
                &messages,
                &tools,
                None,
                &mut sink,
            )
            .await
            .map_err(|e| e.message)?;

        if completion.tool_calls.is_empty() {
            return Ok(completion.text.trim().to_string());
        }

        let calls: Vec<Value> = completion
            .tool_calls
            .iter()
            .map(|tc| {
                json!({
                    "id": tc.id,
                    "type": "function",
                    "function": { "name": tc.name, "arguments": tc.arguments }
                })
            })
            .collect();
        messages.push(json!({
            "role": "assistant",
            "content": if completion.text.is_empty() { Value::Null } else { json!(completion.text) },
            "tool_calls": calls,
        }));

        for tc in &completion.tool_calls {
            let args: Value = serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
            state
                .bus
                .tool(conversation, &format!("sub:{}", tc.name), "start", json!({}));
            let result = match state.registry.invoke(&tc.name, args, &ctx).await {
                Ok(v) => v.to_string(),
                Err(e) => json!({ "ok": false, "error": e.message }).to_string(),
            };
            state
                .bus
                .tool(conversation, &format!("sub:{}", tc.name), "done", json!({}));
            messages.push(json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "content": result,
            }));
        }
    }
    Err("sub-agent exceeded its step budget without a final report".into())
}
