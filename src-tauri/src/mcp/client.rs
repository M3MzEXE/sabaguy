use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};

use crate::config::McpServerConfig;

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
}

enum Transport {
    Stdio {
        child: Child,
        stdin: ChildStdin,
        stdout: BufReader<ChildStdout>,
    },
    Http {
        http: reqwest::Client,
        url: String,
        headers: std::collections::HashMap<String, String>,
        session: Option<String>,
    },
}

impl McpClient {
    pub async fn connect(cfg: &McpServerConfig) -> anyhow::Result<Self> {
        let transport = match cfg.transport.as_str() {
            "stdio" => {
                let mut cmd = tokio::process::Command::new(&cfg.command);
                cmd.args(&cfg.args)
                    .envs(&cfg.env)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .kill_on_drop(true);
                #[cfg(windows)]
                {
                    cmd.creation_flags(0x0800_0000);
                }
                let mut child = cmd.spawn().map_err(|e| {
                    anyhow::anyhow!("failed to spawn MCP server '{}': {e}", cfg.name)
                })?;
                let stdin = child.stdin.take().expect("piped stdin");
                let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
                Transport::Stdio { child, stdin, stdout }
            }
            "sse" | "http" | "streamable_http" => {
                let url = cfg
                    .url
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("MCP server '{}' needs a url", cfg.name))?;
                let mut headers = std::collections::HashMap::new();
                for (k, v) in &cfg.env {
                    headers.insert(k.clone(), v.clone());
                }
                Transport::Http {
                    http: reqwest::Client::new(),
                    url,
                    headers,
                    session: None,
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
        };

        let init = client
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "roots": { "listChanged": false } },
                    "clientInfo": { "name": "sabaguy", "version": "0.1.0" }
                }),
            )
            .await?;
        client.instructions = init["instructions"].as_str().unwrap_or_default().to_string();
        client.notify("notifications/initialized", json!({})).await?;
        client.refresh_tools().await?;
        Ok(client)
    }

    pub async fn refresh_tools(&mut self) -> anyhow::Result<()> {
        let resp = self.request("tools/list", json!({})).await?;
        let mut tools = Vec::new();
        if let Some(arr) = resp["tools"].as_array() {
            for t in arr {
                tools.push(McpToolInfo {
                    name: t["name"].as_str().unwrap_or_default().to_string(),
                    description: t["description"].as_str().unwrap_or_default().to_string(),
                    input_schema: t["inputSchema"].clone(),
                });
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
                let mut line = serde_json::to_string(&msg)?;
                line.push('\n');
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await?;
                Ok(())
            }
            Transport::Http { http, url, headers, session } => {
                let mut rb = http.post(url.as_str()).json(&msg);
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
            Transport::Http { http, url, headers, session } => {
                let mut rb = http
                    .post(url.as_str())
                    .json(&msg)
                    .header("Accept", "application/json, text/event-stream");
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

    pub async fn shutdown(mut self) {
        if let Transport::Stdio { child, .. } = &mut self.transport {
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
}
