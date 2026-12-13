pub mod browser;
pub mod terminal;
pub mod computer;
pub mod files;
pub mod git;

use std::sync::Arc;

use serde_json::{json, Value};

use crate::harness::registry::{Tool, ToolContext, ToolError, ToolFuture, ToolRegistry};

/// Register every built-in tool that the harness can offer to models.
pub fn register_all(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    register_web_tools(registry, state.clone());
    register_memory_tools(registry, state.clone());
    register_memory_pin_tool(registry, state.clone());
    register_skill_tools(registry, state.clone());
    register_file_tools(registry, state.clone());
    register_git_tools(registry, state.clone());
    register_profile_tools(registry, state.clone());
    register_task_tools(registry, state.clone());
    register_plan_tool(registry);
    register_canvas_tools(registry, state.clone());
    register_browser_tools(registry, state.clone());
    register_subagent_tool(registry);
    register_terminal_tool(registry, state.clone());
    register_computer_tools(registry, state);
}

fn register_plan_tool(registry: &ToolRegistry) {
    registry.register(Arc::new(AsyncTool {
        name: "make_plan".to_string(),
        description: "Create a working plan for a multi-step task. Call it when the request needs several steps; pass 2-5 concrete steps in order.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "steps": {
                    "type": "array",
                    "minItems": 2,
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string" },
                            "detail": { "type": "string" }
                        },
                        "required": ["title"]
                    }
                }
            },
            "required": ["steps"]
        }),
        func: |_args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            Box::pin(async move { Ok(json!({ "ok": true })) })
        },
    }));
}
/// A tool defined inline from an async closure.
struct AsyncTool<F> {
    name: String,
    description: String,
    parameters: Value,
    func: F,
}

impl<F> Tool for AsyncTool<F>
where
    F: for<'a> Fn(Value, &'a ToolContext) -> ToolFuture<'static> + Send + Sync,
{
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        &self.description
    }
    fn parameters(&self) -> Value {
        self.parameters.clone()
    }
    fn run<'a>(&'a self, args: Value, ctx: &'a ToolContext) -> ToolFuture<'a> {
        (self.func)(args, ctx)
    }
}

macro_rules! async_tool {
    ($name:expr, $desc:expr, $params:expr, $f:expr) => {
        AsyncTool {
            name: $name.to_string(),
            description: $desc.to_string(),
            parameters: $params,
            func: $f,
        }
    };
}
fn register_web_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "web_search",
        "Search the web and return ranked results (title, url, snippet).",
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "count": { "type": "integer", "minimum": 1, "maximum": 20, "default": 5 }
            },
            "required": ["query"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let query = args["query"].as_str().unwrap_or("").to_string();
                if query.trim().is_empty() {
                    return Err(ToolError::new("query is required"));
                }
                let count = args["count"].as_u64().unwrap_or(5).clamp(1, 20) as usize;
                let results = s
                    .web
                    .search(&query, count)
                    .await
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "results": results }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "web_fetch",
        "Fetch a URL and return extracted text, markdown, links, tables and metadata.",
        json!({
            "type": "object",
            "properties": { "url": { "type": "string" } },
            "required": ["url"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let url = args["url"].as_str().unwrap_or("").to_string();
                if url.trim().is_empty() {
                    return Err(ToolError::new("url is required"));
                }
                let page = s.web.fetch(&url).await.map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({
                    "ok": true,
                    "url": page.url,
                    "finalUrl": page.final_url,
                    "status": page.status,
                    "title": page.title,
                    "markdown": page.markdown.chars().take(12000).collect::<String>(),
                    "links": page.links.into_iter().take(60).collect::<Vec<_>>(),
                    "tables": page.tables,
                    "meta": page.meta,
                    "truncated": page.truncated
                }))
            })
        }
    )));
}

fn register_memory_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "remember",
        "Persist a fact or preference to long-term memory for future sessions.",
        json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" },
                "tags": { "type": "string" }
            },
            "required": ["text"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let text = args["text"].as_str().unwrap_or("");
                if text.trim().is_empty() {
                    return Err(ToolError::new("text is required"));
                }
                let tags = args["tags"].as_str().unwrap_or("");
                let id = s
                    .store
                    .add_memory(text, tags)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "id": id }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "recall",
        "Search long-term memory for facts relevant to a query.",
        json!({
            "type": "object",
            "properties": { "query": { "type": "string" } },
            "required": ["query"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let query = args["query"].as_str().unwrap_or("");
                let hits = s
                    .store
                    .recall(query, 10)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "memories": hits }))
            })
        }
    )));
}

fn register_memory_pin_tool(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "pin_memory",
        "Pin or unpin a long-term memory so it is always in context on every turn.",
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "integer" },
                "pinned": { "type": "boolean", "default": true }
            },
            "required": ["id"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let id = args["id"].as_i64().unwrap_or(0);
                let pinned = args["pinned"].as_bool().unwrap_or(true);
                s.store
                    .set_memory_pinned(id, pinned)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "id": id, "pinned": pinned }))
            })
        }
    )));
}
fn register_skill_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "list_skills",
        "List reusable skills the user has defined.",
        json!({ "type": "object", "properties": {} }),
        move |_args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move { Ok(json!({ "ok": true, "skills": s.skills.list() })) })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "run_skill",
        "Render a prompt skill with parameters and return the expanded prompt to follow.",
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "params": { "type": "object", "additionalProperties": { "type": "string" } }
            },
            "required": ["name"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let name = args["name"].as_str().unwrap_or("");
                let mut params = std::collections::BTreeMap::new();
                if let Some(obj) = args["params"].as_object() {
                    for (k, v) in obj {
                        params.insert(k.clone(), v.as_str().unwrap_or("").to_string());
                    }
                }
                let skill = s
                    .skills
                    .get(name)
                    .ok_or_else(|| ToolError::new(format!("skill '{name}' not found")))?;
                if skill.kind == crate::skills::SkillKind::Script {
                    return Err(ToolError::new(
                        "script skills must be run from the Skills panel, not by the model",
                    ));
                }
                let prompt = s
                    .skills
                    .render(name, &params)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "prompt": prompt, "calls": skill.calls }))
            })
        }
    )));
}

fn register_computer_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "computer_screenshot",
        "Capture the screen and return a PNG data URL for visual understanding.",
        json!({ "type": "object", "properties": {} }),
        move |_args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let dir = s.config.read().computer.screenshot_dir.clone();
                let info = computer::capture_screenshot(Some(&dir))
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "screenshot": info }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "computer_input",
        "Control mouse and keyboard. Each action is gated by the permission policy and requires approval unless allowlisted.",
        json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["click", "move", "type", "key", "hotkey", "scroll"] },
                "x": { "type": "integer" },
                "y": { "type": "integer" },
                "text": { "type": "string" },
                "key": { "type": "string" },
                "amount": { "type": "integer" }
            },
            "required": ["action"]
        }),
        move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let action: computer::InputAction = serde_json::from_value(args)
                    .map_err(|e| ToolError::new(format!("bad input action: {e}")))?;
                let cfg = s.config.read().clone();
                let preview = action.preview();
                let approved = s
                    .computer
                    .authorize(
                        &s.bus,
                        &conversation,
                        &action.action,
                        &preview,
                        cfg.computer.permission,
                        &cfg.computer.allowlist,
                        cfg.computer.confirm_timeout_secs,
                    )
                    .await;
                if !approved {
                    return Ok(json!({ "ok": false, "reason": "action was not approved by the user" }));
                }
                if s.computer.is_aborted() {
                    return Ok(json!({ "ok": false, "reason": "aborted by user" }));
                }
                computer::perform_input(&action).map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "performed": preview }))
            })
        }
    )));
}


fn register_file_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "fs_list",
        "List a directory: names, sizes, whether entries are directories.",
        json!({
            "type": "object",
            "properties": { "path": { "type": "string", "description": "Directory path; empty means the home directory" } }
        }),
        move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let input = args["path"].as_str().unwrap_or("");
                let root = crate::tools::files::workspace_root(&s.data_dir, &conversation);
                let path = crate::tools::files::resolve_in_workspace(&root, input).display().to_string();
                let cfg = s.config.read().files.clone();
                let entries = crate::tools::files::list_dir(&cfg, &path)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "path": path, "entries": entries }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "fs_read",
        "Read a text file (up to 1 MB).",
        json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        }),
        move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let input = args["path"].as_str().unwrap_or("");
                let root = crate::tools::files::workspace_root(&s.data_dir, &conversation);
                let path = crate::tools::files::resolve_in_workspace(&root, input).display().to_string();
                let cfg = s.config.read().files.clone();
                let content = crate::tools::files::read_file(&cfg, &path)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "path": path, "content": content }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "fs_write",
        "Create or overwrite a file with the given content. Parent directories are created.",
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "content": { "type": "string" }
            },
            "required": ["path", "content"]
        }),
        move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let input = args["path"].as_str().unwrap_or("");
                let root = crate::tools::files::workspace_root(&s.data_dir, &conversation);
                let path = crate::tools::files::resolve_in_workspace(&root, input).display().to_string();
                let content = args["content"].as_str().unwrap_or("");
                let cfg = s.config.read().files.clone();
                let bytes = crate::tools::files::write_file(&cfg, &path, content)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "path": path, "bytes": bytes }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "fs_edit",
        "Replace an exact snippet in a file. Errors if the snippet is missing or ambiguous unless all=true.",
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "find": { "type": "string" },
                "replace": { "type": "string" },
                "all": { "type": "boolean", "default": false }
            },
            "required": ["path", "find", "replace"]
        }),
        move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let input = args["path"].as_str().unwrap_or("");
                let root = crate::tools::files::workspace_root(&s.data_dir, &conversation);
                let path = crate::tools::files::resolve_in_workspace(&root, input).display().to_string();
                let find = args["find"].as_str().unwrap_or("");
                let replace = args["replace"].as_str().unwrap_or("");
                let all = args["all"].as_bool().unwrap_or(false);
                let cfg = s.config.read().files.clone();
                let count = crate::tools::files::edit_file(&cfg, &path, find, replace, all)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "path": path, "replaced": count }))
            })
        }
    )));
}

fn register_git_tools(registry: &ToolRegistry, _state: Arc<crate::AppState>) {
    registry.register(Arc::new(async_tool!(
        "git_status",
        "Show the working tree status of a git repository (porcelain + branch).",
        json!({
            "type": "object",
            "properties": { "repo": { "type": "string" } },
            "required": ["repo"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            Box::pin(async move {
                let repo = args["repo"].as_str().unwrap_or("");
                let out = crate::tools::git::status(repo).await;
                Ok(serde_json::to_value(out).unwrap_or_default())
            })
        }
    )));

    registry.register(Arc::new(async_tool!(
        "git_diff",
        "Show unstaged (or staged) changes in a repository, optionally for one file.",
        json!({
            "type": "object",
            "properties": {
                "repo": { "type": "string" },
                "file": { "type": "string" },
                "staged": { "type": "boolean", "default": false }
            },
            "required": ["repo"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            Box::pin(async move {
                let repo = args["repo"].as_str().unwrap_or("");
                let file = args["file"].as_str();
                let staged = args["staged"].as_bool().unwrap_or(false);
                let out = crate::tools::git::diff(repo, file, staged).await;
                Ok(serde_json::to_value(out).unwrap_or_default())
            })
        }
    )));

    registry.register(Arc::new(async_tool!(
        "git_log",
        "Recent commits (one line each) of a repository.",
        json!({
            "type": "object",
            "properties": {
                "repo": { "type": "string" },
                "limit": { "type": "integer", "default": 20 }
            },
            "required": ["repo"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            Box::pin(async move {
                let repo = args["repo"].as_str().unwrap_or("");
                let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 100) as usize;
                let out = crate::tools::git::log(repo, limit).await;
                Ok(serde_json::to_value(out).unwrap_or_default())
            })
        }
    )));

    registry.register(Arc::new(async_tool!(
        "git_commit",
        "Commit changes with a message. Optionally stage all changes first.",
        json!({
            "type": "object",
            "properties": {
                "repo": { "type": "string" },
                "message": { "type": "string" },
                "stage_all": { "type": "boolean", "default": false }
            },
            "required": ["repo", "message"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            Box::pin(async move {
                let repo = args["repo"].as_str().unwrap_or("");
                let message = args["message"].as_str().unwrap_or("update");
                let stage_all = args["stage_all"].as_bool().unwrap_or(false);
                let out = crate::tools::git::commit(repo, message, stage_all).await;
                Ok(serde_json::to_value(out).unwrap_or_default())
            })
        }
    )));
}

fn register_profile_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "profile_get",
        "Read the always-on user profile (name, birthdate, reminders, preferences).",
        json!({ "type": "object", "properties": {} }),
        move |_args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                Ok(json!({ "ok": true, "profile": crate::profile::load(&s.store) }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "profile_update",
        "Merge durable personal facts into the always-on profile. Keys like name, birthdate, reminders, preferences. A null value deletes a key.",
        json!({
            "type": "object",
            "properties": { "profile": { "type": "object", "additionalProperties": true } },
            "required": ["profile"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let patch = &args["profile"];
                let profile = crate::profile::merge(&s.store, patch)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "profile": profile }))
            })
        }
    )));
}

fn register_task_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "schedule_task",
        "Create a scheduled task that runs a prompt later: a reminder, a daily overview, a recurring check. kind is once|daily|weekly|interval.",
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "prompt": { "type": "string", "description": "What the agent should do when it fires" },
                "kind": { "type": "string", "enum": ["once", "daily", "weekly", "interval"] },
                "at": { "type": "string", "description": "RFC3339 datetime for kind=once" },
                "time": { "type": "string", "description": "HH:MM local time for daily/weekly" },
                "weekday": { "type": "integer", "minimum": 0, "maximum": 6, "description": "0=Monday for weekly" },
                "minutes": { "type": "integer", "description": "Interval in minutes" }
            },
            "required": ["title", "prompt", "kind"]
        }),
        move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let schedule = parse_schedule(&args)?;
                let next = crate::scheduler::next_run(&schedule, chrono::Local::now())
                    .map(|d| d.to_rfc3339());
                let id = s
                    .store
                    .create_task(
                        args["title"].as_str().unwrap_or("task"),
                        args["prompt"].as_str().unwrap_or(""),
                        &schedule,
                        &conversation,
                        next.as_deref(),
                    )
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({
                    "ok": true,
                    "id": id,
                    "nextRun": next,
                    "schedule": crate::scheduler::describe(&schedule)
                }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "list_scheduled_tasks",
        "List scheduled tasks with their next run time.",
        json!({ "type": "object", "properties": {} }),
        move |_args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let tasks = s.store.list_tasks().map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "tasks": tasks }))
            })
        }
    )));

    let s = state.clone();
    registry.register(Arc::new(async_tool!(
        "cancel_scheduled_task",
        "Delete a scheduled task by id.",
        json!({
            "type": "object",
            "properties": { "id": { "type": "integer" } },
            "required": ["id"]
        }),
        move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            Box::pin(async move {
                let id = args["id"].as_i64().unwrap_or(0);
                s.store.delete_task(id).map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true }))
            })
        }
    )));
}

pub fn parse_schedule(args: &Value) -> Result<crate::store::TaskSchedule, ToolError> {
    use crate::store::TaskSchedule;
    match args["kind"].as_str().unwrap_or("daily") {
        "once" => {
            let at = args["at"].as_str().unwrap_or("");
            if chrono::DateTime::parse_from_rfc3339(at).is_err() {
                return Err(ToolError::new("kind=once needs an RFC3339 'at' datetime"));
            }
            Ok(TaskSchedule::Once { at: at.to_string() })
        }
        "weekly" => {
            let weekday = args["weekday"].as_u64().unwrap_or(0) as u8;
            Ok(TaskSchedule::Weekly {
                weekday,
                time: args["time"].as_str().unwrap_or("09:00").to_string(),
            })
        }
        "interval" => Ok(TaskSchedule::Interval {
            minutes: args["minutes"].as_u64().unwrap_or(60).max(1),
        }),
        _ => Ok(TaskSchedule::Daily {
            time: args["time"].as_str().unwrap_or("09:00").to_string(),
        }),
    }
}

fn register_browser_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let tool_defs: Vec<(&str, &str, Value)> = vec![
        (
            "browser_open",
            "Open a URL in the built-in headless browser and return the page as markdown. Use this to navigate the web yourself.",
            json!({ "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] }),
        ),
        (
            "browser_click",
            "Click an element (CSS selector) in the built-in browser and return the resulting page.",
            json!({ "type": "object", "properties": { "selector": { "type": "string" } }, "required": ["selector"] }),
        ),
        (
            "browser_type",
            "Type text into an element (CSS selector) in the built-in browser.",
            json!({ "type": "object", "properties": { "selector": { "type": "string" }, "text": { "type": "string" } }, "required": ["selector", "text"] }),
        ),
        (
            "browser_extract",
            "Return the current browser page as markdown.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "browser_screenshot",
            "Screenshot the current browser page (PNG data URL, saved to the thread workspace).",
            json!({ "type": "object", "properties": {} }),
        ),
    ];

    for (name, description, parameters) in tool_defs {
        let s = state.clone();
        let tool_name = name.to_string();
        registry.register(Arc::new(AsyncTool {
            name: name.to_string(),
            description: description.to_string(),
            parameters,
            func: move |args: Value, _ctx: &ToolContext| -> ToolFuture<'static> {
                let s = s.clone();
                let tool_name = tool_name.clone();
                Box::pin(async move {
                    let browser = s.browser.clone();
                    match tool_name.as_str() {
                        "browser_open" => {
                            let url = args["url"].as_str().unwrap_or("").to_string();
                            if url.trim().is_empty() {
                                return Err(ToolError::new("url is required"));
                            }
                            let (title, md, final_url) =
                                tokio::task::spawn_blocking(move || browser.open(&url))
                                    .await
                                    .map_err(|e| ToolError::new(e.to_string()))?
                                    .map_err(|e| ToolError::new(e.to_string()))?;
                            Ok(json!({ "ok": true, "title": title, "url": final_url, "markdown": md.chars().take(12000).collect::<String>() }))
                        }
                        "browser_click" => {
                            let selector = args["selector"].as_str().unwrap_or("").to_string();
                            let (title, md, final_url) =
                                tokio::task::spawn_blocking(move || browser.click(&selector))
                                    .await
                                    .map_err(|e| ToolError::new(e.to_string()))?
                                    .map_err(|e| ToolError::new(e.to_string()))?;
                            Ok(json!({ "ok": true, "title": title, "url": final_url, "markdown": md.chars().take(12000).collect::<String>() }))
                        }
                        "browser_type" => {
                            let selector = args["selector"].as_str().unwrap_or("").to_string();
                            let text = args["text"].as_str().unwrap_or("").to_string();
                            let msg = tokio::task::spawn_blocking(move || browser.type_text(&selector, &text))
                                .await
                                .map_err(|e| ToolError::new(e.to_string()))?
                                .map_err(|e| ToolError::new(e.to_string()))?;
                            Ok(json!({ "ok": true, "result": msg }))
                        }
                        "browser_extract" => {
                            let (title, md, final_url) =
                                tokio::task::spawn_blocking(move || browser.extract())
                                    .await
                                    .map_err(|e| ToolError::new(e.to_string()))?
                                    .map_err(|e| ToolError::new(e.to_string()))?;
                            Ok(json!({ "ok": true, "title": title, "url": final_url, "markdown": md.chars().take(12000).collect::<String>() }))
                        }
                        _ => {
                            let png = tokio::task::spawn_blocking(move || browser.screenshot())
                                .await
                                .map_err(|e| ToolError::new(e.to_string()))?
                                .map_err(|e| ToolError::new(e.to_string()))?;
                            use base64::Engine;
                            let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
                            Ok(json!({ "ok": true, "dataUrl": format!("data:image/png;base64,{b64}") }))
                        }
                    }
                })
            },
        }));
    }

    let s = state;
    registry.register(Arc::new(AsyncTool {
        name: "browser_download".to_string(),
        description: "Download a file URL into the thread workspace and return its path.".to_string(),
        parameters: json!({ "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] }),
        func: move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let url = args["url"].as_str().unwrap_or("").to_string();
                if url.trim().is_empty() {
                    return Err(ToolError::new("url is required"));
                }
                let dir = crate::tools::files::workspace_root(&s.data_dir, &conversation).join("downloads");
                let saved = crate::tools::browser::download(&s.web.http, &url, &dir)
                    .await
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "saved": saved }))
            })
        },
    }));
}

fn register_subagent_tool(registry: &ToolRegistry) {
    registry.register(Arc::new(AsyncTool {
        name: "spawn_subagent".to_string(),
        description: "Delegate a focused subtask (reading many files, research, a small investigation) to a bounded sub-agent. It returns a summary report so your own context stays clean.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "task": { "type": "string", "description": "Complete self-contained instructions for the sub-agent" },
                "max_steps": { "type": "integer", "minimum": 1, "maximum": 12, "default": 6 }
            },
            "required": ["task"]
        }),
        func: move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let conversation = ctx.conversation.clone();
            let state = ctx.state.clone();
            Box::pin(async move {
                let task = args["task"].as_str().unwrap_or("").to_string();
                if task.trim().is_empty() {
                    return Err(ToolError::new("task is required"));
                }
                let steps = args["max_steps"].as_u64().unwrap_or(6).clamp(1, 12) as usize;
                let report = crate::harness::subagent::run(state, &conversation, &task, steps)
                    .await
                    .map_err(ToolError::new)?;
                Ok(json!({ "ok": true, "report": report }))
            })
        },
    }));
}
fn register_terminal_tool(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    registry.register(Arc::new(AsyncTool {
        name: "terminal_run".to_string(),
        description: "Run a shell command in the thread workspace (cmd /C). Requires user approval unless the terminal action is allowlisted. Use it for builds, tests, git, and scripts.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "command": { "type": "string" },
                "cwd": { "type": "string", "description": "Optional absolute directory; defaults to the thread workspace" },
                "timeout_secs": { "type": "integer", "default": 120, "minimum": 5, "maximum": 600 }
            },
            "required": ["command"]
        }),
        func: move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let state = state.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let command = args["command"].as_str().unwrap_or("").trim().to_string();
                if command.is_empty() {
                    return Err(ToolError::new("command is required"));
                }
                let timeout = args["timeout_secs"].as_u64().unwrap_or(120);
                let root = crate::tools::files::workspace_root(&state.data_dir, &conversation);
                let cwd = match args["cwd"].as_str() {
                    Some(dir) if !dir.trim().is_empty() => std::path::PathBuf::from(dir),
                    _ => root,
                };
                std::fs::create_dir_all(&cwd).map_err(|e| ToolError::new(e.to_string()))?;

                let cfg = state.config.read().clone();
                let preview = format!("$ {command}\n  in {}", cwd.display());
                let approved = state
                    .computer
                    .authorize(
                        &state.bus,
                        &conversation,
                        "terminal",
                        &preview,
                        cfg.computer.permission,
                        &cfg.computer.allowlist,
                        cfg.computer.confirm_timeout_secs,
                    )
                    .await;
                if !approved {
                    return Ok(json!({ "ok": false, "reason": "terminal command was not approved" }));
                }
                if state.computer.is_aborted() {
                    return Ok(json!({ "ok": false, "reason": "aborted by user" }));
                }

                let result = crate::tools::terminal::run(&command, &cwd, timeout).await;
                state.bus.emit(crate::events::HarnessEvent::new(
                    "computer",
                    json!({
                        "kind": "terminal",
                        "line": crate::tools::terminal::summary_line(&result),
                        "command": command
                    }),
                ));
                Ok(result)
            })
        },
    }));
}
/// Overlay and canvas authoring. These tools are always registered so the
/// model can always reach them during a call or a normal chat.
fn register_canvas_tools(registry: &ToolRegistry, state: Arc<crate::AppState>) {
    let overlay_doc = "Write a reactive camera overlay (a complete HTML document). Its script receives tracked landmark frames from the call UI via: \
addEventListener(\"message\", e => { const f = e.data; /* f.face (478 pts), f.hands (21 pts each), f.pose (33 pts), f.faceBlendshapes */ }). \
Coordinates are normalized 0..1 of the mirrored camera view, so multiply by canvas width/height. \
Draw props, masks, labels or effects anchored to landmarks: palm = average of hand points 0, 5, 17; rotate toward point 9. \
The overlay runs in a sandboxed iframe (allow-scripts). Example: to put a bottle in the hand, draw a bottle at the palm rotated by atan2(middle - wrist).";

    let s = state.clone();
    registry.register(Arc::new(AsyncTool {
        name: "write_overlay".to_string(),
        description: overlay_doc.to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "File name without extension, e.g. bottle-in-hand" },
                "code": { "type": "string", "description": "The complete HTML document" }
            },
            "required": ["name", "code"]
        }),
        func: move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let name = sanitize_asset_name(args["name"].as_str().unwrap_or("overlay"));
                let code = args["code"].as_str().unwrap_or("");
                if code.trim().is_empty() {
                    return Err(ToolError::new("code is required"));
                }
                let root = crate::tools::files::workspace_root(&s.data_dir, &conversation);
                let path = root.join("overlays").join(format!("{name}.html"));
                let cfg = s.config.read().files.clone();
                crate::tools::files::write_file(&cfg, &path.display().to_string(), code)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({
                    "ok": true,
                    "path": path.display().to_string(),
                    "hint": "Open Call -> overlay -> pick it from the list."
                }))
            })
        },
    }));

    let s = state.clone();
    registry.register(Arc::new(AsyncTool {
        name: "write_canvas".to_string(),
        description: "Write an interactive canvas program (complete HTML document with JS) shown full-screen on the call canvas: games, visualizations, animations, tools. It runs in a sandboxed iframe and can be interacted with. Saved to canvas/<name>.html in the thread workspace.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "html": { "type": "string", "description": "The complete HTML document" }
            },
            "required": ["name", "html"]
        }),
        func: move |args: Value, ctx: &ToolContext| -> ToolFuture<'static> {
            let s = s.clone();
            let conversation = ctx.conversation.clone();
            Box::pin(async move {
                let name = sanitize_asset_name(args["name"].as_str().unwrap_or("canvas"));
                let html = args["html"].as_str().unwrap_or("");
                if html.trim().is_empty() {
                    return Err(ToolError::new("html is required"));
                }
                let root = crate::tools::files::workspace_root(&s.data_dir, &conversation);
                let path = root.join("canvas").join(format!("{name}.html"));
                let cfg = s.config.read().files.clone();
                crate::tools::files::write_file(&cfg, &path.display().to_string(), html)
                    .map_err(|e| ToolError::new(e.to_string()))?;
                Ok(json!({ "ok": true, "path": path.display().to_string() }))
            })
        },
    }));
}

fn sanitize_asset_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let cleaned = cleaned.trim_matches('-').to_string();
    if cleaned.is_empty() { "asset".to_string() } else { cleaned }
}
