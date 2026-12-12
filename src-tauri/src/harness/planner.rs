use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::llm::router::Router;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub index: usize,
    pub title: String,
    pub detail: String,
    pub status: StepStatus,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub goal: String,
    pub steps: Vec<PlanStep>,
}

pub struct Planner;

impl Plan {
    /// A single-step plan used when planning is skipped.
    pub fn single(request: &str) -> Self {
        Self {
            goal: request.to_string(),
            steps: vec![PlanStep {
                index: 0,
                title: "Answer the request".into(),
                detail: "Handle directly, using tools as needed.".into(),
                status: StepStatus::Pending,
            }],
        }
    }
}

const PLANNER_SYSTEM: &str = "You are a planning component of a personal AI agent. \
Break the user's request into a short ordered list of concrete steps that can each be \
executed with tools or a single model turn. Prefer 2-5 steps. Reply with ONLY JSON of the \
shape {\"steps\":[{\"title\":\"...\",\"detail\":\"...\"}]}. No prose, no markdown fences.";

impl Planner {
    /// Ask the model for a plan. Falls back to a single-step plan when the model is
    /// unreachable or returns unparseable output, so the agent always proceeds.
    pub async fn plan(
        &self,
        cfg: &AppConfig,
        router: &Router,
        request: &str,
        history: &str,
        tool_catalogue: &str,
    ) -> Plan {
        let user = format!(
            "Conversation so far (oldest first, may be empty):\n{history}\n\nLatest request: {request}\n\nAvailable tools:\n{tool_catalogue}\n\nReturn the JSON plan for the latest request only."
        );
        let fallback = Plan::single(request);

        let raw = router
            .complete_simple(cfg, crate::config::ModelCategory::Fast, PLANNER_SYSTEM, &user)
            .await;
        let Ok(raw) = raw else { return fallback };
        let json_slice = extract_json(&raw);
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json_slice) else {
            return fallback;
        };
        let Some(steps) = parsed["steps"].as_array() else {
            return fallback;
        };
        let steps: Vec<PlanStep> = steps
            .iter()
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
            .collect();
        if steps.is_empty() {
            return fallback;
        }
        Plan { goal: request.to_string(), steps }
    }
}

fn extract_json(raw: &str) -> String {
    let trimmed = raw.trim();
    let start = trimmed.find('{').unwrap_or(0);
    let end = trimmed.rfind('}').map(|i| i + 1).unwrap_or(trimmed.len());
    trimmed[start..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_json_from_fenced_output() {
        let raw = "Here:\n```json\n{\"steps\":[{\"title\":\"a\"}]}\n```";
        assert_eq!(extract_json(raw), "{\"steps\":[{\"title\":\"a\"}]}");
    }
}
