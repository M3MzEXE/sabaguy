import { useState } from "react";
import { api, type McpServerStatus, type ToolSpec } from "../api";
import { useAsync, useHarnessEvents } from "../hooks";
import { Chip, Notice } from "./ui";

export function ToolsView() {
  const tools = useAsync(() => api.listTools());
  const mcp = useAsync(() => api.mcpList());
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // MCP servers connect at runtime; refresh as soon as the harness reports a change.
  useHarnessEvents((e) => {
    if (e.kind === "tools_changed") {
      tools.reload();
      mcp.reload();
    }
  });

  const connect = async (server: McpServerStatus) => {
    setBusy(server.name);
    setError(null);
    try {
      if (server.connected) await api.mcpDisconnect(server.name);
      else await api.mcpConnect(server.name);
      mcp.reload();
      tools.reload();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Tools</h2>
          <p>Built-in capabilities and connected MCP servers exposed to the agent.</p>
        </div>
        <button
          onClick={() => {
            tools.reload();
            mcp.reload();
          }}
        >
          Refresh
        </button>
      </div>

      {error && <Notice kind="error">{error}</Notice>}

      <div className="settings-group">
        <div className="settings-group-head">
          <h2>MCP servers</h2>
          <span className="mono faint" style={{ fontSize: 10 }}>stdio · http</span>
        </div>
        <div className="settings-group-body">
          {mcp.data?.length === 0 && (
            <div className="faint" style={{ fontSize: 12.5 }}>
              No MCP servers configured. Add them in Settings → MCP or in sabaguy.toml.
            </div>
          )}
          <div className="subtle-list">
            {mcp.data?.map((s) => (
              <div key={s.name} className="subtle-row">
                <div>
                  <div style={{ fontWeight: 500 }}>{s.name}</div>
                  <div className="mono faint" style={{ fontSize: 10.5 }}>
                    {s.transport} · {s.tools.length} tools
                    {s.error ? ` · ${s.error}` : ""}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                  <Chip tone={s.connected ? "sage" : undefined}>
                    {s.connected ? "connected" : "offline"}
                  </Chip>
                  <button onClick={() => connect(s)} disabled={busy === s.name}>
                    {s.connected ? "Disconnect" : "Connect"}
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>

      <div className="settings-group">
        <div className="settings-group-head">
          <h2>Available to the model</h2>
          <span className="mono faint" style={{ fontSize: 10 }}>
            {tools.data?.length ?? 0} tools
          </span>
        </div>
        <div className="settings-group-body">
          <div className="grid-cards">
            {tools.data?.map((t: ToolSpec) => (
              <div key={t.name} className="card">
                <h3 className="mono" style={{ fontSize: 13 }}>{t.name}</h3>
                <p className="desc">{t.description}</p>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
