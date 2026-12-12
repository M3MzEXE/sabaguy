import { useState } from "react";

const VERSION = "1.2.0";
const KEY = "sabaguy.seenVersion";

const HIGHLIGHTS: { title: string; body: string; tag: string }[] = [
  { tag: "release", title: "New home", body: "The project now lives at github.com/M3MzEXE/sabaguy. Update checks and downloads follow the renamed repository." },
  { tag: "license", title: "AGPL-3.0", body: "Sabaguy is released under the GNU Affero General Public License v3. The source stays open, including for network use." },
  { tag: "agent", title: "Files & git", body: "Browse, read, write and edit files; status, diff, log and commit from the Files page or the agent." },
  { tag: "proactive", title: "Scheduled tasks", body: "Reminders, daily overviews and recurring checks that run on their own, even in the tray." },
  { tag: "memory", title: "Always-on profile", body: "Your name, birthday, reminders and preferences stay in context every turn." },
  { tag: "chat", title: "Message actions", body: "Edit and resend, regenerate, copy and react to any message. Titles can be renamed and threads deleted." },
  { tag: "rich", title: "Rich UI blocks", body: "Calendars, email drafts, questions, quizzes, timers, cards, charts and graphics rendered right in the thread." },
  { tag: "artifacts", title: "Artifacts", body: "Long code blocks open in a side panel with live previews for HTML, SVG and Markdown." },
  { tag: "models", title: "Model switcher", body: "Pick the exact model per conversation instead of relying on category priority." },
  { tag: "search", title: "Built-in search", body: "Web search works out of the box; SearXNG, Brave and Tavily remain available." },
  { tag: "desktop", title: "Tray & startup", body: "Minimize to tray, start with Windows, and choose whether boot shows the window or stays in the tray." },
  { tag: "updates", title: "In-app updates", body: "Sabaguy checks GitHub for new releases and can install them for you." },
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
      <div className="onboarding-card" style={{ maxWidth: 620 }}>
        <div className="brand-sub" style={{ marginBottom: 8 }}>what's new</div>
        <h1 style={{ fontSize: 26, marginBottom: 4 }}>Sabaguy 1.2</h1>
        <p style={{ color: "var(--ink-soft)", marginTop: 0 }}>
          A new home, an open license, and everything from the 1.1 daily-life agent update.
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
          <button className="primary" onClick={dismiss}>Start using 1.1</button>
        </div>
      </div>
    </div>
  );
}
