import { useState } from "react";

const VERSION = "2.5.1";
const KEY = "sabaguy.seenVersion";

const HIGHLIGHTS: { title: string; body: string; tag: string }[] = [
  { tag: "speech", title: "Local speech models", body: "Whisper and Moonshine run on your machine for live captions, and Kokoro voices speak replies - EN, PT, FR, ES, JA and more. Manage them in the new Speech settings." },
  { tag: "call", title: "Conversational mic", body: "The mic stays open across rounds: each utterance is sent after you pause, then listening resumes. Voice and language are remembered between calls." },
  { tag: "call", title: "Fast voice turns", body: "Reasoning is forced off during calls, and the agent knows it is on a call with camera frames." },
  { tag: "canvas", title: "Canvas tools", body: "write_canvas and write_overlay are always available so the agent can build interactive canvases and reactive camera overlays." },
  { tag: "chat", title: "Speak when finished", body: "Replies are spoken once complete, with the caption following each spoken word." },
  { tag: "reliability", title: "One turn per thread", body: "No more overlapping runs: a second send waits, and history that a cancelled turn left broken is repaired automatically." },
  { tag: "mcp", title: "MCP, properly", body: "Protocol negotiation, real tool schemas, pagination, graceful shutdown, per-server headers, and hot connect with no restart." },
  { tag: "agent", title: "Smarter after each turn", body: "Optional auto thread titles and memory extraction (off by default), and a self-review of code changes before it answers." },
  { tag: "safety", title: "Safer by default", body: "File tools are sandboxed to the project folder on new installs, installers are filename-sanitized, and only one instance can run." },
  { tag: "ui", title: "Thread polish", body: "Permission queue, background-thread status, stick-to-bottom chat, IME-safe Enter, Ctrl+K palette, drag-and-drop and paste attachments." },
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
        <h1 style={{ fontSize: 26, marginBottom: 4 }}>Sabaguy 2.5.1</h1>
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
