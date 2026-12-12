use serde_json::{json, Value};

/// Minimal MCP host over stdio. Reads newline-delimited JSON-RPC from stdin and
/// writes responses to stdout, exposing Sabaguy's own tools to external clients.
/// Enable with `sabaguy.exe --mcp-server`.
pub fn run_if_requested() -> bool {
    if !std::env::args().any(|a| a == "--mcp-server") {
        return false;
    }
    match run_stdio_server() {
        Ok(()) => {
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("mcp server error: {e}");
            std::process::exit(1);
        }
    }
}

fn run_stdio_server() -> anyhow::Result<()> {
    use std::io::{BufRead, Write};

    let data_dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("sabaguy");
    std::fs::create_dir_all(&data_dir)?;
    let config_path = data_dir.join("sabaguy.toml");
    let cfg = crate::config::load_or_create(&config_path)?;
    // The desktop app may be running and holding this database; wait for it.
    let store = crate::store::MemoryStore::open_busy_timeout(
        &data_dir.join("sabaguy.sqlite3"),
        std::time::Duration::from_secs(10),
    )?;
    let skills = crate::skills::SkillStore::load(&data_dir.join("skills"))?;
    let web = crate::web::WebModule::new(&cfg);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let id = msg["id"].clone();
        let method = msg["method"].as_str().unwrap_or("");
        let params = &msg["params"];

        if id.is_null() {
            continue;
        }

        let response = match method {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "sabaguy", "version": "0.1.0" },
                "instructions": "Sabaguy personal agent. Tools cover web fetch/search, memory and skills."
            }),
            "tools/list" => json!({ "tools": tool_specs() }),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = params["arguments"].clone();
                match call_tool(&rt, &store, &skills, &web, name, args) {
                    Ok(result) => json!({
                        "content": [{ "type": "text", "text": result.to_string() }],
                        "isError": false
                    }),
                    Err(e) => json!({
                        "content": [{ "type": "text", "text": e.to_string() }],
                        "isError": true
                    }),
                }
            }
            _ => {
                writeln!(
                    out,
                    "{}",
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "method not found" } })
                )?;
                out.flush()?;
                continue;
            }
        };
        writeln!(out, "{}", json!({ "jsonrpc": "2.0", "id": id, "result": response }))?;
        out.flush()?;
    }
    Ok(())
}

fn tool_specs() -> Vec<Value> {
    vec![
        json!({
            "name": "web_fetch",
            "description": "Fetch a URL and return extracted markdown text.",
            "inputSchema": {
                "type": "object",
                "properties": { "url": { "type": "string" } },
                "required": ["url"]
            }
        }),
        json!({
            "name": "web_search",
            "description": "Search the web via the configured provider.",
            "inputSchema": {
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }
        }),
        json!({
            "name": "remember",
            "description": "Store a fact in long-term memory.",
            "inputSchema": {
                "type": "object",
                "properties": { "text": { "type": "string" }, "tags": { "type": "string" } },
                "required": ["text"]
            }
        }),
        json!({
            "name": "recall",
            "description": "Recall memories relevant to a query.",
            "inputSchema": {
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }
        }),
        json!({
            "name": "list_skills",
            "description": "List user-defined skills.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}

fn call_tool(
    rt: &tokio::runtime::Runtime,
    store: &crate::store::MemoryStore,
    skills: &crate::skills::SkillStore,
    web: &crate::web::WebModule,
    name: &str,
    args: Value,
) -> anyhow::Result<Value> {
    match name {
        "web_fetch" => {
            let url = args["url"].as_str().unwrap_or("");
            let page = rt.block_on(web.fetch(url))?;
            Ok(json!({
                "url": page.url,
                "title": page.title,
                "markdown": page.markdown.chars().take(12000).collect::<String>(),
                "links": page.links.into_iter().take(40).collect::<Vec<_>>()
            }))
        }
        "web_search" => {
            let query = args["query"].as_str().unwrap_or("");
            let results = rt.block_on(web.search(query, 5))?;
            Ok(json!(results))
        }
        "remember" => {
            let text = args["text"].as_str().unwrap_or("");
            let tags = args["tags"].as_str().unwrap_or("");
            let id = store.add_memory(text, tags)?;
            Ok(json!({ "id": id }))
        }
        "recall" => {
            let query = args["query"].as_str().unwrap_or("");
            let hits = store.recall(query, 10)?;
            Ok(json!(hits))
        }
        "list_skills" => Ok(json!(skills.list())),
        other => anyhow::bail!("unknown tool '{other}'"),
    }
}
