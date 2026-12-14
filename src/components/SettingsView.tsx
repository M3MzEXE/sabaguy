import { useCallback, useEffect, useState } from "react";
import {
  api,
  type Category,
  type LmStudioModelInfo,
  type McpServerConfig,
  type Routing,
  type SettingsView as SettingsData,
  type OpenRouterModel,
  type UpdateInfo,
} from "../api";
import { useAsync } from "../hooks";
import { Chip, Field, Notice, Section } from "./ui";
import { SpeechModels } from "./SpeechModels";

const CATEGORIES: Category[] = ["chat", "coding", "vision", "fast", "agentic"];

const CATEGORY_HELP: Record<Category, string> = {
  chat: "Everyday conversation.",
  coding: "Code generation and review.",
  vision: "Images, screenshots, game frames.",
  fast: "Planning, titles, cheap subtasks.",
  agentic: "Tool calling and multi-step tasks.",
};

type Tab = "models" | "routing" | "speech" | "web" | "agent" | "computer" | "mcp" | "link" | "about";

const TABS: { id: Tab; label: string }[] = [
  { id: "models", label: "Models" },
  { id: "routing", label: "Routing" },
  { id: "speech", label: "Speech" },
  { id: "web", label: "Web" },
  { id: "agent", label: "Agent" },
  { id: "computer", label: "Computer" },
  { id: "mcp", label: "MCP" },
  { id: "link", label: "Mobile link" },
  { id: "about", label: "About" },
];

function parsePairs(text: string, separator: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const index = trimmed.indexOf(separator);
    if (index > 0) out[trimmed.slice(0, index).trim()] = trimmed.slice(index + 1).trim();
  }
  return out;
}

const emptyMcpServer = (): McpServerConfig => ({
  name: "new-server",
  transport: "stdio",
  command: "",
  args: [],
  env: {},
  url: null,
  enabled: false,
});

export function SettingsView() {
  const { data, error, reload, setData } = useAsync(() => api.getSettings());
  const [draft, setDraft] = useState<SettingsData | null>(null);
  const [tab, setTab] = useState<Tab>("models");
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [secrets, setSecrets] = useState({
    openrouter: "",
    lmstudio: "",
    brave: "",
    tavily: "",
    scrape: "",
  });
  const [models, setModels] = useState<{ provider: string; id?: string; error?: string }[]>([]);
  const [modelBusy, setModelBusy] = useState(false);
  const [lmModels, setLmModels] = useState<LmStudioModelInfo[] | null>(null);
  const [lmError, setLmError] = useState<string | null>(null);
  const [lmBusy, setLmBusy] = useState<string | null>(null);
  const [lmOutput, setLmOutput] = useState<string | null>(null);
  const [downloadName, setDownloadName] = useState("");
  const [linkPassword, setLinkPassword] = useState("");
  const [orModels, setOrModels] = useState<OpenRouterModel[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [updateBusy, setUpdateBusy] = useState<string | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);

  useEffect(() => {
    if (data) setDraft(structuredClone(data));
  }, [data]);

  const refreshLm = useCallback(async () => {
    setLmBusy("refresh");
    setLmError(null);
    try {
      setLmModels(await api.lmstudioModels());
    } catch (e) {
      setLmModels(null);
      setLmError(String(e));
    } finally {
      setLmBusy(null);
    }
  }, []);

  useEffect(() => {
    if (tab === "models") refreshLm();
  }, [tab, refreshLm]);

  if (error) return <Notice kind="error">{error}</Notice>;
  if (!draft) return <div className="spinner-line" style={{ width: 240 }} />;

  const save = async (patch: unknown, message = "Saved.") => {
    setStatus(null);
    try {
      const updated = await api.saveConfig(patch);
      setData(updated);
      setStatus({ kind: "ok", text: message });
      setSecrets({ openrouter: "", lmstudio: "", brave: "", tavily: "", scrape: "" });
    } catch (e) {
      setStatus({ kind: "error", text: String(e) });
    }
  };

  const setChain = (cat: Category, chain: string[]) => {
    setDraft({ ...draft, routing: { ...draft.routing, [cat]: chain } });
  };

  const loadModels = async () => {
    setModelBusy(true);
    try {
      const [remote, meta] = await Promise.all([
        api.listModels(),
        api.openrouterModels().catch(() => [] as OpenRouterModel[]),
      ]);
      setModels(remote);
      setOrModels(meta);
    } finally {
      setModelBusy(false);
    }
  };

  const lmAction = async (action: "load" | "unload" | "download", model: string) => {
    setLmBusy(`${action}:${model}`);
    setLmOutput(null);
    try {
      const result = await api.lmstudioAction(action, model);
      const text = [`$ ${result.command}`, result.stdout.trim(), result.stderr.trim()]
        .filter(Boolean)
        .join("\n");
      setLmOutput(text || `(exit code ${result.code})`);
      await refreshLm();
    } catch (e) {
      setLmError(String(e));
    } finally {
      setLmBusy(null);
    }
  };

  const routing: Routing = draft.routing;

  const availableModels = Array.from(
    new Set([
      ...models.filter((m) => m.id).map((m) => (m.provider === "lmstudio" ? `lmstudio:${m.id}` : m.id!)),
      ...(lmModels ?? []).map((m) => `lmstudio:${m.id}`),
    ])
  ).sort();

  const capabilityHint = (value: string): { label: string; tone?: "accent" | "sage" | "danger" } | null => {
    if (!value.startsWith("lmstudio:")) {
      const meta = orModels.find((m) => m.id === value);
      if (!meta) return null;
      const bits: string[] = [];
      if (meta.inputModalities?.includes("image")) bits.push("vision");
      if (meta.supportedParameters?.includes("tools")) bits.push("tools");
      if (meta.supportedParameters?.includes("reasoning")) bits.push("reasoning");
      return bits.length > 0 ? { label: bits.join(" · "), tone: "accent" } : null;
    }
    const id = value.slice("lmstudio:".length);
    const m = (lmModels ?? []).find((x) => x.id === id);
    if (!m) return null;
    if (m.kind === "embeddings") return { label: "embedding · not for chat", tone: "danger" };
    if (m.kind === "vlm") return { label: "vision capable", tone: "sage" };
    return { label: "text model" };
  };

  const mcpServers = draft.mcpServers ?? [];
  const updateMcpServer = (index: number, patch: Partial<McpServerConfig>) => {
    const next = mcpServers.map((s, i) => (i === index ? { ...s, ...patch } : s));
    setDraft({ ...draft, mcpServers: next });
  };

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Settings</h2>
          <p>Everything is stored locally. Keys are shown only as “saved” and never sent back.</p>
        </div>
        <button onClick={reload}>Discard changes</button>
      </div>

      <div className="settings-tabs">
        {TABS.map((t) => (
          <button
            key={t.id}
            className={`settings-tab ${tab === t.id ? "active" : ""}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {status && <Notice kind={status.kind === "ok" ? "ok" : "error"}>{status.text}</Notice>}

      {tab === "models" && (
        <>
          <Section
            title="OpenRouter"
            meta={draft.providers.openrouter.hasKey ? "key saved" : "no key"}
          >
            <div className="field-row">
              <Field
                label="API key"
                help={
                  draft.providers.openrouter.hasKey
                    ? "A key is saved. Enter a new one to replace it."
                    : "Paste your OpenRouter key. It stays on this machine."
                }
              >
                <input
                  type="password"
                  placeholder={draft.providers.openrouter.hasKey ? "•••••••• (saved)" : "sk-or-…"}
                  value={secrets.openrouter}
                  onChange={(e) => setSecrets({ ...secrets, openrouter: e.target.value })}
                />
              </Field>
              <Field label="Base URL" help="Change only for a proxy or mirror.">
                <input
                  value={draft.providers.openrouter.baseUrl}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      providers: {
                        ...draft.providers,
                        openrouter: { ...draft.providers.openrouter, baseUrl: e.target.value },
                      },
                    })
                  }
                />
              </Field>
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <button
                className="primary"
                onClick={() =>
                  save({
                    providers: {
                      openrouter: {
                        apiKey: secrets.openrouter,
                        baseUrl: draft.providers.openrouter.baseUrl,
                      },
                    },
                  })
                }
              >
                Save OpenRouter
              </button>
              <button onClick={loadModels} disabled={modelBusy}>
                {modelBusy ? "Testing…" : "Test connection"}
              </button>
            </div>
          </Section>

          <Section title="LM Studio" meta="local server · native API">
            <div className="field-row">
              <Field label="Server URL" help="LM Studio → Developer → Local Server. Default port 1234.">
                <input
                  value={draft.providers.lmstudio.baseUrl}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      providers: {
                        ...draft.providers,
                        lmstudio: { ...draft.providers.lmstudio, baseUrl: e.target.value },
                      },
                    })
                  }
                />
              </Field>
              <Field label="API key" help="LM Studio accepts any value; it is ignored locally.">
                <input
                  type="password"
                  placeholder={draft.providers.lmstudio.hasKey ? "•••••••• (saved)" : "lm-studio"}
                  value={secrets.lmstudio}
                  onChange={(e) => setSecrets({ ...secrets, lmstudio: e.target.value })}
                />
              </Field>
            </div>
            <div style={{ display: "flex", gap: 8, marginBottom: 14 }}>
              <button
                className="primary"
                onClick={() =>
                  save({
                    providers: {
                      lmstudio: {
                        apiKey: secrets.lmstudio,
                        baseUrl: draft.providers.lmstudio.baseUrl,
                      },
                    },
                  })
                }
              >
                Save LM Studio
              </button>
              <button onClick={refreshLm} disabled={lmBusy === "refresh"}>
                {lmBusy === "refresh" ? "Checking…" : "Refresh models"}
              </button>
            </div>

            {lmError && (
              <Notice kind="error">
                {lmError}
                <div style={{ marginTop: 6 }}>
                  Start the local server in LM Studio, then press “Refresh models”.
                </div>
              </Notice>
            )}

            {lmModels && (
              <>
                <div className="mono faint" style={{ fontSize: 10, marginBottom: 4 }}>
                  MODELS · {lmModels.length} · {lmModels.filter((m) => m.state === "loaded").length} loaded
                </div>
                {lmModels.length === 0 && (
                  <div className="faint" style={{ fontSize: 12.5 }}>
                    No models installed yet. Download one below.
                  </div>
                )}
                {lmModels.map((m) => (
                  <div className="model-row" key={m.id}>
                    <span className={`dot ${m.state === "loaded" ? "on" : "off"}`} />
                    <span className="id">{m.id}</span>
                    <Chip tone={m.state === "loaded" ? "sage" : undefined}>
                      {m.state === "loaded" ? "loaded" : "idle"}
                    </Chip>
                    <Chip tone={m.kind === "vlm" ? "accent" : undefined}>{m.kind}</Chip>
                    {m.maxContextLength > 0 && (
                      <span className="mono faint" style={{ fontSize: 10 }}>
                        {(m.maxContextLength / 1000).toFixed(0)}k ctx
                      </span>
                    )}
                    {m.state === "loaded" ? (
                      <button
                        disabled={lmBusy === `unload:${m.id}`}
                        onClick={() => lmAction("unload", m.id)}
                      >
                        Unload
                      </button>
                    ) : (
                      <button
                        disabled={lmBusy === `load:${m.id}`}
                        onClick={() => lmAction("load", m.id)}
                      >
                        Load
                      </button>
                    )}
                  </div>
                ))}

                <div style={{ display: "flex", gap: 8, marginTop: 14 }}>
                  <input
                    placeholder="Model to download, e.g. qwen2.5-7b-instruct"
                    value={downloadName}
                    onChange={(e) => setDownloadName(e.target.value)}
                  />
                  <button
                    disabled={!downloadName.trim() || lmBusy === `download:${downloadName}`}
                    onClick={() => lmAction("download", downloadName)}
                  >
                    Download
                  </button>
                </div>
                {lmOutput && (
                  <pre
                    className="mono"
                    style={{
                      marginTop: 12,
                      fontSize: 11,
                      background: "var(--paper-soft)",
                      border: "1px solid var(--line)",
                      padding: 10,
                      whiteSpace: "pre-wrap",
                      maxHeight: 180,
                      overflowY: "auto",
                    }}
                  >
                    {lmOutput}
                  </pre>
                )}
              </>
            )}
          </Section>
        </>
      )}

      {tab === "routing" && (
        <Section title="Model routing" meta="first match wins, then fallback">
          <Notice>
            Order matters: the first model is tried first, then the next on failure or
            rate-limit. Pick a detected model from the dropdown or type any id. Prefix with{" "}
            <span className="mono">lmstudio:</span> to use the local server.
          </Notice>
          {CATEGORIES.map((cat) => (
            <Field key={cat} label={`${cat} · ${CATEGORY_HELP[cat]}`}>
              <div className="chain-editor">
                {routing[cat].map((m, i) => {
                  const hint = capabilityHint(m);
                  return (
                    <div className="chain-row" key={i}>
                      <input
                        list={`models-${cat}`}
                        value={m}
                        placeholder="provider/model-id"
                        onChange={(e) => {
                          const next = [...routing[cat]];
                          next[i] = e.target.value;
                          setChain(cat, next);
                        }}
                      />
                      {hint && <span className="chip" style={{ alignSelf: "center" }}>{hint.label}</span>}
                      <button onClick={() => setChain(cat, routing[cat].filter((_, j) => j !== i))}>
                        ×
                      </button>
                    </div>
                  );
                })}
                <datalist id={`models-${cat}`}>
                  {availableModels.map((m) => (
                    <option key={m} value={m} />
                  ))}
                </datalist>
              </div>
              <button onClick={() => setChain(cat, [...routing[cat], ""])}>+ add model</button>
            </Field>
          ))}
          <label className="toggle" style={{ marginBottom: 12 }}>
            <input
              type="checkbox"
              checked={routing.describe_images}
              onChange={(e) =>
                setDraft({ ...draft, routing: { ...routing, describe_images: e.target.checked } })
              }
            />
            Describe images with a vision model when the main model cannot see them
          </label>
          <Field
            label="Context windows"
            help="Tokens per model id, used for history compaction. Leave empty to use the default."
          >
            <div className="chain-editor">
              {Object.entries(routing.context_windows ?? {}).map(([modelId, tokens]) => (
                <div className="chain-row" key={modelId}>
                  <input
                    value={modelId}
                    onChange={(e) => {
                      const next = { ...(routing.context_windows ?? {}) };
                      delete next[modelId];
                      next[e.target.value] = tokens;
                      setDraft({ ...draft, routing: { ...routing, context_windows: next } });
                    }}
                  />
                  <input
                    type="number"
                    style={{ maxWidth: 120 }}
                    value={tokens}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        routing: {
                          ...routing,
                          context_windows: {
                            ...(routing.context_windows ?? {}),
                            [modelId]: Number(e.target.value),
                          },
                        },
                      })
                    }
                  />
                  <button
                    onClick={() => {
                      const next = { ...(routing.context_windows ?? {}) };
                      delete next[modelId];
                      setDraft({ ...draft, routing: { ...routing, context_windows: next } });
                    }}
                  >
                    ×
                  </button>
                </div>
              ))}
            </div>
            <button
              onClick={() =>
                setDraft({
                  ...draft,
                  routing: {
                    ...routing,
                    context_windows: { ...(routing.context_windows ?? {}), "": 32000 },
                  },
                })
              }
            >
              + add model
            </button>
          </Field>
          <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
            <button className="primary" onClick={() => save({ routing })}>
              Save routing
            </button>
            <button onClick={loadModels} disabled={modelBusy}>
              {modelBusy ? "Loading…" : "Refresh model list"}
            </button>
            {availableModels.length > 0 && (
              <span className="mono faint" style={{ fontSize: 10.5 }}>
                {availableModels.length} models detected
              </span>
            )}
          </div>
          {models.some((m) => m.error) && (
            <div style={{ marginTop: 10 }}>
              {models
                .filter((m) => m.error)
                .map((m, i) => (
                  <div key={i} className="mono faint" style={{ fontSize: 11 }}>
                    {m.provider}: {m.error}
                  </div>
                ))}
            </div>
          )}
        </Section>
      )}

      {tab === "speech" && <SpeechModels />}

      {tab === "web" && (
        <Section title="Web" meta="search · scrape">
          <div className="field-row">
            <Field label="Search provider" help="SearXNG needs the JSON format enabled.">
              <select
                value={draft.web.searchProvider}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    web: {
                      ...draft.web,
                      searchProvider: e.target.value as SettingsData["web"]["searchProvider"],
                    },
                  })
                }
              >
                <option value="builtin">Built-in (no setup)</option>
                <option value="searxng">SearXNG (self-hosted)</option>
                <option value="brave">Brave Search API</option>
                <option value="tavily">Tavily</option>
              </select>
            </Field>
            <Field label="SearXNG URL">
              <input
                value={draft.web.searxngUrl}
                onChange={(e) =>
                  setDraft({ ...draft, web: { ...draft.web, searxngUrl: e.target.value } })
                }
              />
            </Field>
          </div>
          <div className="field-row">
            <Field label="Brave API key" help={draft.web.hasBraveKey ? "Saved." : "Optional."}>
              <input
                type="password"
                placeholder={draft.web.hasBraveKey ? "•••••••• (saved)" : ""}
                value={secrets.brave}
                onChange={(e) => setSecrets({ ...secrets, brave: e.target.value })}
              />
            </Field>
            <Field label="Tavily API key" help={draft.web.hasTavilyKey ? "Saved." : "Optional."}>
              <input
                type="password"
                placeholder={draft.web.hasTavilyKey ? "•••••••• (saved)" : ""}
                value={secrets.tavily}
                onChange={(e) => setSecrets({ ...secrets, tavily: e.target.value })}
              />
            </Field>
          </div>
          <div className="field-row">
            <Field
              label="Scrape API key"
              help={draft.web.hasScrapeKey ? "Saved." : "Optional API-backed scraper."}
            >
              <input
                type="password"
                placeholder={draft.web.hasScrapeKey ? "•••••••• (saved)" : ""}
                value={secrets.scrape}
                onChange={(e) => setSecrets({ ...secrets, scrape: e.target.value })}
              />
            </Field>
            <Field label="Scrape API base">
              <input
                value={draft.web.scrapeApiBase}
                onChange={(e) =>
                  setDraft({ ...draft, web: { ...draft.web, scrapeApiBase: e.target.value } })
                }
              />
            </Field>
          </div>
          <button
            className="primary"
            onClick={() =>
              save({
                web: {
                  searchProvider: draft.web.searchProvider,
                  searxngUrl: draft.web.searxngUrl,
                  braveApiKey: secrets.brave,
                  tavilyApiKey: secrets.tavily,
                  scrapeApiKey: secrets.scrape,
                  scrapeApiBase: draft.web.scrapeApiBase,
                },
              })
            }
          >
            Save web settings
          </button>
        </Section>
      )}

      {tab === "agent" && (
        <Section title="Agent" meta="harness behavior">
          <div className="field-row">
            <Field label="Max steps per turn" help="Tool-calling iterations before the turn stops.">
              <input
                type="number"
                min={1}
                max={50}
                value={draft.agent.max_steps}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    agent: { ...draft.agent, max_steps: Number(e.target.value) },
                  })
                }
              />
            </Field>
            <Field label="Max tokens" help="Completion cap for each model call.">
              <input
                type="number"
                min={64}
                value={draft.agent.max_tokens}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    agent: { ...draft.agent, max_tokens: Number(e.target.value) },
                  })
                }
              />
            </Field>
          </div>
          <div className="field-row">
            <Field label="Temperature">
              <input
                type="number"
                step={0.05}
                min={0}
                max={2}
                value={draft.agent.temperature}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    agent: { ...draft.agent, temperature: Number(e.target.value) },
                  })
                }
              />
            </Field>
            <Field label="History messages kept">
              <input
                type="number"
                min={2}
                value={draft.agent.history_limit}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    agent: { ...draft.agent, history_limit: Number(e.target.value) },
                  })
                }
              />
            </Field>
          </div>
          <div className="field-row">
            <Field label="Planning" help="Auto plans only multi-step requests; Never skips the planning round-trip.">
              <select
                value={draft.agent.planning}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    agent: { ...draft.agent, planning: e.target.value as SettingsData["agent"]["planning"] },
                  })
                }
              >
                <option value="auto">Auto</option>
                <option value="always">Always plan</option>
                <option value="never">Never plan</option>
              </select>
            </Field>
            <Field label="Proactive turns" help="Let scheduled tasks run the model on their own.">
              <select
                value={draft.proactive.auto_run ? "on" : "off"}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    proactive: { ...draft.proactive, auto_run: e.target.value === "on" },
                  })
                }
              >
                <option value="on">Run automatically</option>
                <option value="off">Notify only</option>
              </select>
            </Field>
          </div>
          <Field
            label="Verify command"
            help="Run after coding edits to check the work (e.g. npm test or cargo test). Empty disables."
          >
            <input
              value={draft.agent.verify_command}
              placeholder="npm test"
              onChange={(e) =>
                setDraft({ ...draft, agent: { ...draft.agent, verify_command: e.target.value } })
              }
            />
          </Field>
          <label className="toggle" style={{ marginBottom: 8 }}>
            <input
              type="checkbox"
              checked={draft.agent.auto_title}
              onChange={(e) =>
                setDraft({ ...draft, agent: { ...draft.agent, auto_title: e.target.checked } })
              }
            />
            Auto thread titles (extra model call per thread)
          </label>
          <label className="toggle" style={{ marginBottom: 12 }}>
            <input
              type="checkbox"
              checked={draft.agent.auto_memory}
              onChange={(e) =>
                setDraft({ ...draft, agent: { ...draft.agent, auto_memory: e.target.checked } })
              }
            />
            Auto memory extraction (extra model call per turn)
          </label>
          <Field label="System prompt" help="Blank uses the built-in Sabaguy persona.">
            <textarea
              rows={4}
              value={draft.agent.system_prompt}
              onChange={(e) =>
                setDraft({ ...draft, agent: { ...draft.agent, system_prompt: e.target.value } })
              }
            />
          </Field>
          <button
            className="primary"
            onClick={() => save({ agent: draft.agent, proactive: draft.proactive })}
          >
            Save agent settings
          </button>
        </Section>
      )}

      {tab === "computer" && (
        <Section title="Computer use" meta="permissions">
          <Field
            label="Permission policy"
            help="Ask shows a preview and waits for approval before every physical action."
          >
            <select
              value={draft.computer.permission}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  computer: {
                    ...draft.computer,
                    permission: e.target.value as SettingsData["computer"]["permission"],
                  },
                })
              }
            >
              <option value="ask">Ask every time</option>
              <option value="allowlist">Allowlist only</option>
              <option value="deny">Deny all input</option>
            </select>
          </Field>
          <Field label="Allowlisted actions" help="Comma separated: click, type, key, hotkey, scroll, move">
            <input
              value={draft.computer.allowlist.join(", ")}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  computer: {
                    ...draft.computer,
                    allowlist: e.target.value
                      .split(",")
                      .map((s) => s.trim())
                      .filter(Boolean),
                  },
                })
              }
            />
          </Field>
          <Field label="Screenshot directory" help="Blank keeps screenshots in memory only.">
            <input
              value={draft.computer.screenshot_dir}
              onChange={(e) =>
                setDraft({ ...draft, computer: { ...draft.computer, screenshot_dir: e.target.value } })
              }
            />
          </Field>
          <Field
            label="File tool roots"
            help="One directory per line. Empty allows the whole filesystem; set roots to sandbox files and git tools."
          >
            <textarea
              rows={3}
              value={draft.files.allowed_roots.join("\n")}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  files: {
                    allowed_roots: e.target.value.split("\n").map((s) => s.trim()).filter(Boolean),
                  },
                })
              }
            />
          </Field>
          {draft.files.allowed_roots.length === 0 && (
            <Notice>
              File tools can currently reach the whole disk. Add roots above to sandbox them.
            </Notice>
          )}
          <button
            className="primary"
            onClick={() => save({ computer: draft.computer, files: draft.files })}
          >
            Save computer settings
          </button>
        </Section>
      )}

      {tab === "mcp" && (
        <Section title="MCP servers" meta={`${mcpServers.length} configured`}>
          <Notice>
            Tools from connected servers appear to the model as{" "}
            <span className="mono">mcp__&lt;server&gt;__&lt;tool&gt;</span>. Connect or disconnect
            from the Tools page after saving.
          </Notice>
          {mcpServers.map((server, i) => {
            const live = draft.mcp.find((s) => s.name === server.name);
            return (
              <div
                key={i}
                style={{ border: "1px solid var(--line)", padding: 14, marginBottom: 12 }}
              >
                <div style={{ display: "flex", gap: 10, alignItems: "center", marginBottom: 10 }}>
                  <input
                    value={server.name}
                    style={{ maxWidth: 220 }}
                    onChange={(e) => updateMcpServer(i, { name: e.target.value })}
                  />
                  <select
                    value={server.transport}
                    style={{ maxWidth: 130 }}
                    onChange={(e) => updateMcpServer(i, { transport: e.target.value })}
                  >
                    <option value="stdio">stdio</option>
                    <option value="http">http</option>
                  </select>
                  <label className="toggle">
                    <input
                      type="checkbox"
                      checked={server.enabled}
                      onChange={(e) => updateMcpServer(i, { enabled: e.target.checked })}
                    />
                    enabled
                  </label>
                  <span style={{ flex: 1 }} />
                  {live && (
                    <Chip tone={live.connected ? "sage" : undefined}>
                      {live.connected ? `connected · ${live.tools.length} tools` : "offline"}
                    </Chip>
                  )}
                  <button
                    className="danger"
                    onClick={() =>
                      setDraft({
                        ...draft,
                        mcpServers: mcpServers.filter((_, j) => j !== i),
                      })
                    }
                  >
                    Remove
                  </button>
                </div>
                {server.transport === "stdio" ? (
                  <div className="field-row">
                    <Field label="Command">
                      <input
                        value={server.command}
                        placeholder="npx"
                        onChange={(e) => updateMcpServer(i, { command: e.target.value })}
                      />
                    </Field>
                    <Field label="Arguments" help="Space separated.">
                      <input
                        value={server.args.join(" ")}
                        placeholder="-y @modelcontextprotocol/server-filesystem C:\Docs"
                        onChange={(e) =>
                          updateMcpServer(i, {
                            args: e.target.value.split(" ").filter(Boolean),
                          })
                        }
                      />
                    </Field>
                  </div>
                ) : (
                  <Field label="URL">
                    <input
                      value={server.url ?? ""}
                      placeholder="https://example.com/mcp"
                      onChange={(e) => updateMcpServer(i, { url: e.target.value })}
                    />
                  </Field>
                )}
                {server.transport === "stdio" ? (
                  <Field label="Environment" help="One KEY=VALUE per line.">
                    <textarea
                      rows={2}
                      value={Object.entries(server.env).map(([k, v]) => `${k}=${v}`).join("\n")}
                      onChange={(e) => updateMcpServer(i, { env: parsePairs(e.target.value, "=") })}
                    />
                  </Field>
                ) : (
                  <Field label="Headers" help="One Header: Value per line, e.g. Authorization: Bearer …">
                    <textarea
                      rows={2}
                      value={Object.entries(server.headers ?? {})
                        .map(([k, v]) => `${k}: ${v}`)
                        .join("\n")}
                      onChange={(e) =>
                        updateMcpServer(i, { headers: parsePairs(e.target.value, ":") })
                      }
                    />
                  </Field>
                )}
              </div>
            );
          })}
          <div style={{ display: "flex", gap: 8 }}>
            <button
              onClick={() =>
                setDraft({ ...draft, mcpServers: [...mcpServers, emptyMcpServer()] })
              }
            >
              + Add server
            </button>
            <button
              className="primary"
              onClick={() => save({ mcp: { servers: draft.mcpServers } })}
            >
              Save MCP servers
            </button>
          </div>
        </Section>
      )}

      {tab === "link" && (
        <Section title="Mobile link" meta={draft.link.running ? "server running" : "off"}>
          <Notice>
            Set a password here, then open the Sabaguy app on your phone, enter this PC's
            address and that password. The phone streams chat, files and calls through this PC.
          </Notice>
          <label className="toggle" style={{ marginBottom: 12 }}>
            <input
              type="checkbox"
              checked={draft.link.enabled}
              onChange={(e) =>
                setDraft({ ...draft, link: { ...draft.link, enabled: e.target.checked } })
              }
            />
            Enable the mobile link server on this PC
          </label>
          <Field
            label="Link password"
            help={draft.link.hasPassword ? "A password is set. Enter a new one to replace it." : "Choose a password you will type on the phone."}
          >
            <input
              type="password"
              placeholder={draft.link.hasPassword ? "•••••••• (saved)" : "choose a password"}
              value={linkPassword}
              onChange={(e) => setLinkPassword(e.target.value)}
            />
          </Field>
          <Field label="Port">
            <input
              type="number"
              value={draft.link.port}
              onChange={(e) =>
                setDraft({ ...draft, link: { ...draft.link, port: Number(e.target.value) } })
              }
            />
          </Field>
          <button
            className="primary"
            onClick={() =>
              save({
                link: {
                  enabled: draft.link.enabled,
                  password: linkPassword,
                  port: draft.link.port,
                },
              })
            }
          >
            Save & start link
          </button>
          <div className="field-help" style={{ marginTop: 12 }}>
            On your phone, open the app and enter this PC's local IP and port{" "}
            <span className="mono">{draft.link.port}</span>. You can find the IP with
            <span className="mono"> ipconfig</span> on this PC.
          </div>
        </Section>
      )}
      {tab === "about" && (
        <>
          <Section title="Updates" meta={`v${draft.version}`}>
            {updateError && <Notice kind="error">{updateError}</Notice>}
            {update && (
              <Notice kind={update.available ? "info" : "ok"}>
                {update.available
                  ? `Version ${update.latest} is available (you have ${update.current}).`
                  : `You are up to date (v${update.current}).`}
              </Notice>
            )}
            {update?.available && update.notes && (
              <pre
                className="mono"
                style={{
                  fontSize: 11,
                  background: "var(--paper-soft)",
                  border: "1px solid var(--line)",
                  padding: 10,
                  maxHeight: 160,
                  overflowY: "auto",
                  whiteSpace: "pre-wrap",
                }}
              >
                {update.notes}
              </pre>
            )}
            <div style={{ display: "flex", gap: 8, marginTop: 10 }}>
              <button
                onClick={async () => {
                  setUpdateBusy("check");
                  setUpdateError(null);
                  try {
                    setUpdate(await api.checkForUpdates());
                  } catch (e) {
                    setUpdateError(String(e));
                  } finally {
                    setUpdateBusy(null);
                  }
                }}
                disabled={updateBusy === "check"}
              >
                {updateBusy === "check" ? "Checking…" : "Check for updates"}
              </button>
              {update?.available && update.installerUrl && update.installerName && (
                <button
                  className="primary"
                  onClick={async () => {
                    setUpdateBusy("install");
                    setUpdateError(null);
                    try {
                      await api.installUpdate(update.installerUrl!, update.installerName!);
                    } catch (e) {
                      setUpdateError(String(e));
                      setUpdateBusy(null);
                    }
                  }}
                  disabled={updateBusy === "install"}
                >
                  {updateBusy === "install" ? "Installing…" : "Install update"}
                </button>
              )}
            </div>
            <div className="field-help" style={{ marginTop: 8 }}>
              Updates come from github.com/M3MzEXE/sabaguy. Your data in the data
              directory is kept when the installer upgrades the app.
            </div>
          </Section>

          <Section title="Startup & tray" meta={draft.startup.autostart ? "on" : "off"}>
            <label className="toggle" style={{ marginBottom: 12 }}>
              <input
                type="checkbox"
                checked={draft.startup.autostart}
                onChange={async (e) => {
                  const next = await api.setStartup(e.target.checked, draft.startup.mode);
                  setDraft({ ...draft, startup: next });
                }}
              />
              Start Sabaguy when Windows starts
            </label>
            <Field
              label="When it starts with Windows"
              help="Tray keeps it out of the way; Window opens it right away."
            >
              <select
                value={draft.startup.mode}
                disabled={!draft.startup.autostart}
                onChange={async (e) => {
                  const mode = e.target.value as "window" | "tray";
                  const next = await api.setStartup(draft.startup.autostart, mode);
                  setDraft({ ...draft, startup: next });
                }}
              >
                <option value="window">Show the window</option>
                <option value="tray">Stay in the tray</option>
              </select>
            </Field>
            <div className="field-help">
              Closing the window keeps Sabaguy in the tray. Quit from the tray menu.
            </div>
          </Section>

          <Section title="Paths" meta="local storage">
            <div className="subtle-list">
              <div className="subtle-row">
                <span className="faint">Config file</span>
                <span className="mono" style={{ fontSize: 11 }}>{draft.paths.configFile}</span>
              </div>
              <div className="subtle-row">
                <span className="faint">Data directory</span>
                <span className="mono" style={{ fontSize: 11 }}>{draft.paths.dataDir}</span>
              </div>
              <div className="subtle-row">
                <span className="faint">Skills directory</span>
                <span className="mono" style={{ fontSize: 11 }}>{draft.paths.skillsDir}</span>
              </div>
            </div>
            <div className="field-help" style={{ marginTop: 12 }}>
              Nothing leaves this machine except the API calls you authorize.
            </div>
          </Section>
        </>
      )}
    </div>
  );
}
