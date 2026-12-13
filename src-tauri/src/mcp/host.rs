use std::collections::HashMap;

use parking_lot::RwLock;
use serde::Serialize;
use serde_json::{json, Value};

use crate::config::McpServerConfig;
use crate::harness::registry::{ToolError, ToolRegistry};
use crate::mcp::client::McpClient;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub name: String,
    pub transport: String,
    pub connected: bool,
    pub tools: Vec<String>,
    pub error: Option<String>,
}

pub struct McpHost {
    servers: RwLock<HashMap<String, std::sync::Arc<tokio::sync::Mutex<McpClient>>>>,
    status: RwLock<HashMap<String, ServerStatus>>,
    configs: RwLock<Vec<McpServerConfig>>,
    /// server -> tool -> input schema, so the model sees real parameters.
    schemas: RwLock<HashMap<String, HashMap<String, Value>>>,
}

struct McpTool {
    full: String,
    server: String,
    tool: String,
    schema: Value,
    state: std::sync::Arc<crate::AppState>,
}

impl crate::harness::registry::Tool for McpTool {
    fn name(&self) -> &str {
        &self.full
    }
    fn description(&self) -> &str {
        "Tool provided by an MCP server"
    }
    fn parameters(&self) -> Value {
        if self.schema.is_object() {
            self.schema.clone()
        } else {
            json!({ "type": "object", "additionalProperties": true })
        }
    }
    fn run<'a>(
        &'a self,
        args: Value,
        _ctx: &'a crate::harness::registry::ToolContext,
    ) -> crate::harness::registry::ToolFuture<'a> {
        let server = self.server.clone();
        let tool = self.tool.clone();
        let state = self.state.clone();
        Box::pin(async move {
            state
                .mcp
                .call_tool(&server, &tool, args)
                .await
                .map_err(|e| ToolError::new(e.to_string()))
        })
    }
}

impl McpHost {
    pub fn new(configs: Vec<McpServerConfig>) -> Self {
        let status = configs
            .iter()
            .map(|c| {
                (
                    c.name.clone(),
                    ServerStatus {
                        name: c.name.clone(),
                        transport: c.transport.clone(),
                        connected: false,
                        tools: Vec::new(),
                        error: None,
                    },
                )
            })
            .collect();
        Self {
            servers: RwLock::new(HashMap::new()),
            status: RwLock::new(status),
            configs: RwLock::new(configs),
            schemas: RwLock::new(HashMap::new()),
        }
    }

    pub fn set_configs(&self, configs: Vec<McpServerConfig>) {
        *self.configs.write() = configs;
    }

    pub fn statuses(&self) -> Vec<ServerStatus> {
        let mut out: Vec<_> = self.status.read().values().cloned().collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub async fn connect(&self, name: &str) -> anyhow::Result<Vec<String>> {
        let cfg = self
            .configs
            .read()
            .iter()
            .find(|c| c.name == name)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("unknown MCP server '{name}'"))?;

        self.set_status(name, |s| {
            s.connected = false;
            s.error = None;
        });

        match McpClient::connect(&cfg).await {
            Ok(client) => {
                let tools: Vec<String> = client.tools.iter().map(|t| t.name.clone()).collect();
                let schemas: HashMap<String, Value> = client
                    .tools
                    .iter()
                    .map(|t| (t.name.clone(), t.input_schema.clone()))
                    .collect();
                self.schemas.write().insert(name.to_string(), schemas);
                let transport = cfg.transport.clone();
                self.servers
                    .write()
                    .insert(name.to_string(), std::sync::Arc::new(tokio::sync::Mutex::new(client)));
                self.set_status(name, |s| {
                    s.connected = true;
                    s.tools = tools.clone();
                    s.transport = transport;
                    s.error = None;
                });
                Ok(tools)
            }
            Err(e) => {
                let msg = e.to_string();
                self.set_status(name, |s| {
                    s.connected = false;
                    s.error = Some(msg.clone());
                });
                Err(e)
            }
        }
    }

    pub async fn disconnect(&self, name: &str, registry: &ToolRegistry) {
        // Remove this server's tools so a disconnected server leaves nothing behind.
        if let Some(status) = self.status.read().get(name) {
            for tool in &status.tools {
                registry.unregister(&format!("mcp__{name}__{tool}"));
            }
        }
        self.schemas.write().remove(name);
        let client = self.servers.write().remove(name);
        if let Some(client) = client {
            if let Some(mutex) = std::sync::Arc::into_inner(client) {
                mutex.into_inner().shutdown().await;
            }
        }
        self.set_status(name, |s| {
            s.connected = false;
            s.tools.clear();
        });
    }

    pub async fn disconnect_all(&self, registry: &ToolRegistry) {
        let names: Vec<String> = self.servers.read().keys().cloned().collect();
        for n in names {
            self.disconnect(&n, registry).await;
        }
    }

    pub async fn call_tool(&self, server: &str, tool: &str, args: Value) -> anyhow::Result<Value> {
        let client = self
            .servers
            .read()
            .get(server)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("MCP server '{server}' is not connected"))?;
        let mut guard = client.lock().await;
        let result = guard.call_tool(tool, args).await;
        if let Err(e) = &result {
            let message = e.to_string();
            self.set_status(server, |s| s.error = Some(message));
        }
        result
    }

    /// Register every connected server's tools into the harness registry as
    /// `mcp__<server>__<tool>`.
    pub fn register_tools(&self, registry: &ToolRegistry, state: std::sync::Arc<crate::AppState>) {
        let statuses = self.status.read();
        let schemas = self.schemas.read();
        for (name, status) in statuses.iter() {
            if !status.connected {
                continue;
            }
            for tool in &status.tools {
                let server = name.clone();
                let full = format!("mcp__{server}__{tool}");
                let schema = schemas
                    .get(name)
                    .and_then(|m| m.get(tool))
                    .cloned()
                    .unwrap_or(Value::Null);
                registry.register(std::sync::Arc::new(McpTool {
                    full,
                    server,
                    tool: tool.clone(),
                    schema,
                    state: state.clone(),
                }));
            }
        }
    }

    fn set_status(&self, name: &str, f: impl FnOnce(&mut ServerStatus)) {
        let mut guard = self.status.write();
        let entry = guard.entry(name.to_string()).or_insert_with(|| ServerStatus {
            name: name.to_string(),
            transport: "stdio".into(),
            connected: false,
            tools: Vec::new(),
            error: None,
        });
        f(entry);
    }
}
