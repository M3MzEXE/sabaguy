import { useState } from "react";
import { api } from "../api";

const KEY = "sabaguy.onboarded";

export function Onboarding() {
  const [show, setShow] = useState(() => !localStorage.getItem(KEY));
  const [step, setStep] = useState(0);
  const [key, setKey] = useState("");
  const [lmUrl, setLmUrl] = useState("http://localhost:1234/v1");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!show) return null;

  const finish = async (saveKey: boolean) => {
    if (saveKey) {
      setBusy(true);
      setError(null);
      try {
        const patch: Record<string, unknown> = {
          providers: {
            openrouter: { apiKey: key },
            lmstudio: { baseUrl: lmUrl },
          },
        };
        await api.saveConfig(patch);
      } catch (e) {
        setError(String(e));
        setBusy(false);
        return;
      }
      setBusy(false);
    }
    localStorage.setItem(KEY, "1");
    setShow(false);
  };

  return (
    <div className="permission-backdrop">
      <div className="onboarding-card">
        {step === 0 && (
          <>
            <div className="brand-sub" style={{ marginBottom: 8 }}>welcome</div>
            <h1 style={{ fontSize: 30, marginBottom: 10 }}>Sabaguy</h1>
            <p style={{ color: "var(--ink-soft)", marginTop: 0 }}>
              A local-first personal agent for Windows. It chats, searches, edits files, uses git,
              schedules reminders and can act on its own. Everything stays on this machine except
              the model calls you authorize.
            </p>
            <ul className="onboard-list">
              <li><span className="mono">01</span> Bring your own keys: OpenRouter, or LM Studio for fully local models.</li>
              <li><span className="mono">02</span> Pick models per task in Settings → Routing.</li>
              <li><span className="mono">03</span> Ask for anything: reminders, research, drafts, games.</li>
            </ul>
            <div className="permission-actions">
              <button onClick={() => finish(false)}>Skip setup</button>
              <button className="primary" onClick={() => setStep(1)}>Connect a model</button>
            </div>
          </>
        )}
        {step === 1 && (
          <>
            <div className="brand-sub" style={{ marginBottom: 8 }}>connect</div>
            <h1 style={{ fontSize: 24, marginBottom: 10 }}>Bring your own model</h1>
            <div className="field">
              <label>OpenRouter API key</label>
              <input
                type="password"
                placeholder="sk-or-…"
                value={key}
                onChange={(e) => setKey(e.target.value)}
              />
              <div className="field-help">
                Stored only in %APPDATA%\sabaguy\sabaguy.toml on this machine.
              </div>
            </div>
            <div className="field">
              <label>LM Studio server URL (optional)</label>
              <input value={lmUrl} onChange={(e) => setLmUrl(e.target.value)} />
              <div className="field-help">Leave the default if you run LM Studio locally.</div>
            </div>
            {error && <div className="notice error">{error}</div>}
            <div className="permission-actions">
              <button onClick={() => finish(false)} disabled={busy}>Skip</button>
              <button className="primary" onClick={() => finish(true)} disabled={busy}>
                {busy ? "Saving…" : "Save & finish"}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
