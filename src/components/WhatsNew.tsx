import { useState } from "react";

const VERSION = "2.2.0";
const KEY = "sabaguy.seenVersion";

const HIGHLIGHTS: { title: string; body: string; tag: string }[] = [
  { tag: "planning", title: "The model decides", body: "No more planning on every message. The agent plans only when it calls make_plan, or when you type /plan." },
  { tag: "thinking", title: "Reasoning control", body: "Pick off, default, low, medium or max per conversation for models that support it." },
  { tag: "workspace", title: "Per-thread project folder", body: "Each thread works inside its own folder under the app data dir, with git checkpoints you can recover." },
  { tag: "browser", title: "Built-in browser", body: "The agent can open pages, click, type, extract content, screenshot and download files in headless Chrome." },
  { tag: "agents", title: "Sub-agents", body: "spawn_subagent delegates big reads and research so the main thread stays focused." },
  { tag: "coding", title: "Verify loop", body: "After editing code it runs your verify command and fixes failures before answering." },
  { tag: "memory", title: "Long threads keep working", body: "History compacts against each model's configured context window instead of silently degrading." },
  { tag: "mcp", title: "MCP that works", body: "Windows command resolution fixed, clear errors, and servers connect or disconnect without restarting the app." },
  { tag: "web", title: "Reliable search", body: "Built-in search parses DuckDuckGo lite and tells you when a source blocks it instead of returning nothing." },
  { tag: "chat", title: "Attachments persist", body: "Images and files you send stay visible in the thread after reload." },
  { tag: "rich", title: "Artifacts everywhere", body: "Code blocks of 5+ lines become artifacts in the drawer and in the new Artifacts tab." },
  { tag: "composer", title: "Slash commands", body: "/model, /think, /plan, /search, /file, /skill, /task, /memory and /clear right in the composer." },
  { tag: "memory", title: "Pinned memories", body: "Star facts and preferences so they are loaded on every turn, next to your profile." },
  { tag: "speed", title: "Tokens per second", body: "Each answer shows its speed so you can tell which model or setting is slow." },
  { tag: "updates", title: "Updates from the repo", body: "Sabaguy reads the installer folder at github.com/M3MzEXE/sabaguy and installs the newest version for you." },
];

export function WhatsNew() {
  const [show, setShow] = useState(
    () => Boolean(localStorage.getItem("sabaguy.onboarded")) && localStorage.getItem(KEY) !== VERSION
  );
  if (!show) return null;
  const dismiss = () => {
    localStorage.setItem(KEY, VERSION);
    setShow(false);
  };
  return (
    <div className="permission-backdrop">
      <div className="onboarding-card" style={{ maxWidth: 640 }}>
        <div className="brand-sub" style={{ marginBottom: 8 }}>what's new</div>
        <h1 style={{ fontSize: 26, marginBottom: 4 }}>Sabaguy 2.2</h1>
        <p style={{ color: "var(--ink-soft)", marginTop: 0 }}>
          The deep-work update: a real browser, sub-agents, project workspaces, and a quieter
          harness that only plans when it needs to.
        </p>
        <div className="whatsnew-grid">
          {HIGHLIGHTS.map((h) => (
            <div key={h.title} className="whatsnew-item">
              <span className="mono faint" style={{ fontSize: 9.5, textTransform: "uppercase" }}>{h.tag}</span>
              <div style={{ fontWeight: 500, margin: "2px 0" }}>{h.title}</div>
              <div style={{ fontSize: 12, color: "var(--ink-soft)" }}>{h.body}</div>
            </div>
          ))}
        </div>
        <div className="permission-actions">
          <button className="primary" onClick={dismiss}>Start using 2.0</button>
        </div>
      </div>
    </div>
  );
}
