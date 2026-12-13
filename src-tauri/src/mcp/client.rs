use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};

use crate::config::McpServerConfig;

/// Newest protocol revision this client implements.
pub const LATEST_PROTOCOL: &str = "2025-06-18";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

pub struct McpClient {
    pub name: String,
    transport: Transport,
    next_id: AtomicI64,
    pub tools: Vec<McpToolInfo>,
    pub instructions: String,
    pub protocol_version: String,
}

enum Transport {
    Stdio {
        child: Child,
        stdin: Option<ChildStdin>,
        stdout: BufReader<ChildStdout>,
    },
    Http {
        http: reqwest::Client,
        url: String,
        headers: std::collections::HashMap<String, String>,
        session: Option<String>,
        protocol: String,
    },
}

impl McpClient {
    pub async fn connect(cfg: &McpServerConfig) -> anyhow::Result<Self> {
        let transport = match cfg.transport.as_str() {
            "stdio" => {
                if cfg.command.trim().is_empty() {
                    anyhow::bail!(
                        "MCP server '{}' has no command. Fill in Command (e.g. npx) or switch its transport to http.",
                        cfg.name
                    );
                }
                let (program, prefix) = resolve_command(&cfg.command);
                // Keep the server's stderr for diagnostics instead of discarding it.
                let log_path = std::env::temp_dir().join(format!(
                    "sabaguy-mcp-{}.log",
                    cfg.name.replace(|c: char| !c.is_alphanumeric(), "-")
                ));
                let stderr = std::fs::File::create(&log_path)
                    .map(Stdio::from)
                    .unwrap_or_else(|_| Stdio::null());
                let mut cmd = tokio::process::Command::new(&program);
                cmd.args(&prefix)
                    .args(&cfg.args)
                    .envs(&cfg.env)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(stderr)
                    .kill_on_drop(true);
                #[cfg(windows)]
                {
                    cmd.creation_flags(0x0800_0000);
                }
                let mut child = cmd.spawn().map_err(|e| {
                    anyhow::anyhow!(
                        "failed to spawn MCP server '{}' ({}): {e}",
                        cfg.name,
                        cfg.command
                    )
                })?;
                let stdin = child.stdin.take().expect("piped stdin");
                let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
                Transport::Stdio { child, stdin: Some(stdin), stdout }
            }
            "sse" | "http" | "streamable_http" => {
                let url = cfg
                    .url
                    .clone()
                    .filter(|u| !u.trim().is_empty())
                    .ok_or_else(|| anyhow::anyhow!("MCP server '{}' needs a url", cfg.name))?;
                let mut headers = cfg.headers.clone();
                // 1.x configs stored HTTP headers in env; keep accepting them.
                if headers.is_empty() {
                    headers = cfg.env.clone();
                }
                Transport::Http {
                    http: reqwest::Client::new(),
                    url,
                    headers,
                    session: None,
                    protocol: LATEST_PROTOCOL.to_string(),
                }
            }
            other => anyhow::bail!("unsupported MCP transport '{other}'"),
        };

        let mut client = Self {
            name: cfg.name.clone(),
            transport,
            next_id: AtomicI64::new(1),
            tools: Vec::new(),
            instructions: String::new(),
            protocol_version: LATEST_PROTOCOL.to_string(),
        };

        let init = client
            .request(
                "initialize",
                json!({
                    "protocolVersion": LATEST_PROTOCOL,
                    "capabilities": { "roots": { "listChanged": false } },
                    "clientInfo": {
                        "name": "sabaguy",
                        "title": "Sabaguy",
                        "version": crate::update::CURRENT_VERSION
                    }
                }),
            )
            .await?;
        if let Some(version) = init["protocolVersion"].as_str() {
            client.protocol_version = version.to_string();
            if let Transport::Http { protocol, .. } = &mut client.transport {
                *protocol = version.to_string();
            }
        }
        client.instructions = init["instructions"].as_str().unwrap_or_default().to_string();
        client.notify("notifications/initialized", json!({})).await?;
        client.refresh_tools().await?;
        Ok(client)
    }

    pub async fn refresh_tools(&mut self) -> anyhow::Result<()> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        // tools/list is paginated; follow nextCursor until it stops.
        loop {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let resp = self.request("tools/list", params).await?;
            if let Some(arr) = resp["tools"].as_array() {
                for t in arr {
                    tools.push(McpToolInfo {
                        name: t["name"].as_str().unwrap_or_default().to_string(),
                        description: t["description"].as_str().unwrap_or_default().to_string(),
                        input_schema: t["inputSchema"].clone(),
                    });
                }
            }
            match resp["nextCursor"].as_str() {
                Some(next) if !next.is_empty() => cursor = Some(next.to_string()),
                _ => break,
            }
        }
        self.tools = tools;
        Ok(())
    }

    pub async fn call_tool(&mut self, name: &str, args: Value) -> anyhow::Result<Value> {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": args }),
        )
        .await
    }

    async fn notify(&mut self, method: &str, params: Value) -> anyhow::Result<()> {
        let msg = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        match &mut self.transport {
            Transport::Stdio { stdin, .. } => {
                let stdin = stdin
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("MCP server '{}' is shutting down", self.name))?;
                let mut line = serde_json::to_string(&msg)?;
                line.push('\n');
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await?;
                Ok(())
            }
            Transport::Http { http, url, headers, session, protocol } => {
                let mut rb = http
                    .post(url.as_str())
                    .header("MCP-Protocol-Version", protocol.as_str())
                    .json(&msg);
                for (k, v) in headers.iter() {
                    rb = rb.header(k.as_str(), v.as_str());
                }
                if let Some(s) = session {
                    rb = rb.header("mcp-session-id", s.as_str());
                }
                let _ = rb.send().await?;
                Ok(())
            }
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });

        match &mut self.transport {
            Transport::Stdio { stdin, stdout, .. } => {
                let stdin = stdin
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("MCP server '{}' is shutting down", self.name))?;
                let mut line = serde_json::to_string(&msg)?;
                line.push('\n');
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await?;

                let mut buf = String::new();
                loop {
                    buf.clear();
                    let n = tokio::time::timeout(
                        std::time::Duration::from_secs(60),
                        stdout.read_line(&mut buf),
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("MCP server '{}' timed out", self.name))??;
                    if n == 0 {
                        anyhow::bail!("MCP server '{}' closed the connection", self.name);
                    }
                    let Ok(v) = serde_json::from_str::<Value>(buf.trim()) else { continue };
                    if v["id"].as_i64() == Some(id) {
                        if let Some(err) = v.get("error") {
                            anyhow::bail!("MCP error: {}", err);
                        }
                        return Ok(v["result"].clone());
                    }
                }
            }
            Transport::Http { http, url, headers, session, protocol } => {
                let mut rb = http
                    .post(url.as_str())
                    .json(&msg)
                    .header("Accept", "application/json, text/event-stream")
                    .header("MCP-Protocol-Version", protocol.as_str());
                for (k, v) in headers.iter() {
                    rb = rb.header(k.as_str(), v.as_str());
                }
                if let Some(s) = session {
                    rb = rb.header("mcp-session-id", s.as_str());
                }
                let resp = rb.send().await?;
                if let Some(sid) = resp
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|v| v.to_str().ok())
                {
                    *session = Some(sid.to_string());
                }
                if !resp.status().is_success() {
                    anyhow::bail!("MCP HTTP error {}", resp.status());
                }
                let body = resp.text().await?;
                let payload = extract_sse_json(&body).unwrap_or(&body);
                let v: Value = serde_json::from_str(payload.trim())?;
                if let Some(err) = v.get("error") {
                    anyhow::bail!("MCP error: {}", err);
                }
                Ok(v["result"].clone())
            }
        }
    }

    /// Close stdin, give the server a moment to exit, then kill it.
    pub async fn shutdown(mut self) {
        if let Transport::Stdio { child, stdin, .. } = &mut self.transport {
            *stdin = None;
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await;
            let _ = child.kill().await;
        }
    }
}

/// Streamable-HTTP servers may reply as SSE; pull the last JSON `data:` payload out.
fn extract_sse_json(body: &str) -> Option<&str> {
    let mut last = None;
    for line in body.lines() {
        if let Some(rest) = line.strip_prefix("data:") {
            let rest = rest.trim();
            if rest.starts_with('{') {
                last = Some(rest);
            }
        }
    }
    last
}

/// Find an executable on PATH, honoring PATHEXT (so `npx` resolves to npx.cmd).
pub fn which(command: &str) -> Option<std::path::PathBuf> {
    // Explicit paths win as-is.
    let direct = std::path::Path::new(command);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into());
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(command);
        if candidate.is_file() {
            return Some(candidate);
        }
        for ext in exts.split(';') {
            let ext = ext.trim();
            if ext.is_empty() {
                continue;
            }
            let candidate = dir.join(format!("{command}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// On Windows, `.cmd`/`.bat` shims (npm, npx, uvx) cannot be executed directly;
/// run them through `cmd /c`. Returns the program and the args to prepend.
pub fn resolve_command(command: &str) -> (String, Vec<String>) {
    match which(command) {
        Some(path) => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if ext == "cmd" || ext == "bat" {
                (
                    "cmd".to_string(),
                    vec!["/c".to_string(), path.display().to_string()],
                )
            } else {
                (path.display().to_string(), Vec::new())
            }
        }
        None => (command.to_string(), Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sse_payload() {
        let body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n\n";
        let json = extract_sse_json(body).unwrap();
        let v: Value = serde_json::from_str(json).unwrap();
        assert_eq!(v["result"]["ok"], true);
    }

    #[test]
    fn resolves_real_executables() {
        #[cfg(windows)]
        {
            let found = which("cmd");
            assert!(found.is_some(), "cmd.exe must be on PATH");
            let (program, prefix) = resolve_command("cmd");
            assert!(program.to_lowercase().ends_with("cmd.exe"));
            assert!(prefix.is_empty());
        }
    }

    #[test]
    fn wraps_cmd_shims() {
        // A temporary PATH containing only a .cmd shim must be wrapped with cmd /c.
        let dir = std::env::temp_dir().join(format!("sabaguy-shim-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let shim = dir.join("fake-npx.cmd");
        std::fs::write(&shim, "@echo off\n").unwrap();
        let old = std::env::var_os("PATH");
        std::env::set_var("PATH", &dir);
        let (program, prefix) = resolve_command("fake-npx");
        match old {
            Some(v) => std::env::set_var("PATH", v),
            None => std::env::remove_var("PATH"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
        #[cfg(windows)]
        {
            assert_eq!(program, "cmd");
            assert_eq!(prefix[0], "/c");
            assert!(prefix[1].to_lowercase().ends_with("fake-npx.cmd"));
        }
        #[cfg(not(windows))]
        {
            let _ = (program, prefix);
        }
    }
}
