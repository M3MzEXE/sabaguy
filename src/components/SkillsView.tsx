import { useState } from "react";
import { api, type SkillSummary } from "../api";
import { useAsync } from "../hooks";
import { Chip, Notice } from "./ui";

interface Props {
  onSendToChat: (text: string) => void;
}

export function SkillsView({ onSendToChat }: Props) {
  const { data, error, reload } = useAsync(() => api.listSkills());
  const [running, setRunning] = useState<SkillSummary | null>(null);
  const [params, setParams] = useState<Record<string, string>>({});
  const [output, setOutput] = useState<string | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmed, setConfirmed] = useState<string | null>(null);

  const run = (skill: SkillSummary) => {
    setRunning(skill);
    setParams({});
    setOutput(null);
    setPreview(null);
  };

  const act = async () => {
    if (!running) return;
    setBusy(true);
    setOutput(null);
    try {
        if (running.kind === "script") {
          // Script skills execute real commands: require an explicit second press.
          if (confirmed !== running.name) {
            setConfirmed(running.name);
            setOutput(
              `This will run:\n  ${running.command || "(no command set)"}\n\nPress Run again to confirm.`
            );
            return;
          }
          setConfirmed(null);
          const result = await api.runScriptSkill(running.name, params);
        setOutput(
          [result.stdout, result.stderr].filter(Boolean).join("\n") ||
            `(exit code ${result.code})`
        );
      } else {
        const rendered = await api.previewSkill(running.name, params);
        setPreview(rendered);
      }
    } catch (e) {
      setOutput(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (error) return <Notice kind="error">{error}</Notice>;

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Skills</h2>
          <p>Reusable, parameterized capabilities. Stored as TOML in your data directory.</p>
        </div>
        <button onClick={reload}>Reload</button>
      </div>

      {data && data.length === 0 && (
        <Notice>
          No skills found. Drop TOML files into the skills directory shown in Settings → Paths, or
          use the bundled ones under <span className="mono">skills/</span> in the project.
        </Notice>
      )}

      <div className="grid-cards">
        {data?.map((s) => (
          <div key={s.name} className="card">
            <h3>{s.name}</h3>
            <p className="desc">{s.description || "No description."}</p>
            <div className="meta-row">
              <Chip tone={s.kind === "script" ? "accent" : "sage"}>{s.kind}</Chip>
              {s.category && <Chip>{s.category}</Chip>}
              {s.params.map((p) => (
                <Chip key={p.name}>
                  {p.name}
                  {p.required ? "*" : ""}
                </Chip>
              ))}
              {s.calls.length > 0 && <Chip>composes {s.calls.length}</Chip>}
            </div>
            <div style={{ marginTop: 12, display: "flex", gap: 6 }}>
              <button onClick={() => run(s)}>Invoke</button>
              <button
                className="danger"
                onClick={async () => {
                  await api.deleteSkill(s.name);
                  reload();
                }}
              >
                Delete
              </button>
            </div>
          </div>
        ))}
      </div>

      {running && (
        <div className="settings-group" style={{ marginTop: 18, maxWidth: 560 }}>
          <div className="settings-group-head">
            <h2>Invoke · {running.name}</h2>
            <button className="ghost" onClick={() => setRunning(null)}>close</button>
          </div>
          <div className="settings-group-body">
            {running.params.length === 0 && (
              <div className="faint" style={{ fontSize: 12.5, marginBottom: 10 }}>
                This skill takes no parameters.
              </div>
            )}
            {running.params.map((p) => (
              <div className="field" key={p.name}>
                <label>
                  {p.name}
                  {p.required ? " *" : ""}
                </label>
                <input
                  placeholder={p.default ?? p.description}
                  value={params[p.name] ?? ""}
                  onChange={(e) => setParams((prev) => ({ ...prev, [p.name]: e.target.value }))}
                />
              </div>
            ))}
            <div style={{ display: "flex", gap: 8 }}>
              <button className="primary" onClick={act} disabled={busy}>
                {running.kind === "script" ? "Run" : "Preview prompt"}
              </button>
              {preview && (
                <button onClick={() => onSendToChat(preview)}>Send to chat</button>
              )}
            </div>
            {output && (
              <pre
                className="mono"
                style={{
                  marginTop: 12,
                  fontSize: 11.5,
                  background: "var(--paper-soft)",
                  border: "1px solid var(--line)",
                  padding: 12,
                  whiteSpace: "pre-wrap",
                  maxHeight: 260,
                  overflowY: "auto",
                }}
              >
                {output}
              </pre>
            )}
            {preview && (
              <div style={{ marginTop: 12 }}>
                <div className="mono faint" style={{ fontSize: 10, marginBottom: 4 }}>
                  RENDERED PROMPT
                </div>
                <pre
                  className="mono"
                  style={{
                    fontSize: 11.5,
                    background: "var(--paper-soft)",
                    border: "1px solid var(--line)",
                    padding: 12,
                    whiteSpace: "pre-wrap",
                  }}
                >
                  {preview}
                </pre>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
