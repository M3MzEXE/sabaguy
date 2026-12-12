import { useEffect, useState } from "react";
import { api } from "../api";
import { useAsync } from "../hooks";
import { Field, Notice, Section } from "./ui";

function ProfileEditor() {
  const [name, setName] = useState("");
  const [birthdate, setBirthdate] = useState("");
  const [reminders, setReminders] = useState("");
  const [preferences, setPreferences] = useState("");
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .profileGet()
      .then((p) => {
        setName(String(p.name ?? ""));
        setBirthdate(String(p.birthdate ?? ""));
        const asLines = (v: unknown) => (Array.isArray(v) ? v.join("\n") : String(v ?? ""));
        setReminders(asLines(p.reminders));
        setPreferences(asLines(p.preferences));
      })
      .catch((e) => setError(String(e)));
  }, []);

  const save = async () => {
    setError(null);
    try {
      await api.profileMerge({
        name,
        birthdate,
        reminders: reminders.split("\n").map((s) => s.trim()).filter(Boolean),
        preferences: preferences.split("\n").map((s) => s.trim()).filter(Boolean),
      });
      setSaved(true);
      setTimeout(() => setSaved(false), 1500);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <Section title="Profile" meta="always in context">
      {error && <Notice kind="error">{error}</Notice>}
      <div className="field-row">
        <Field label="Name">
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder="What should it call you?" />
        </Field>
        <Field label="Birthdate">
          <input value={birthdate} onChange={(e) => setBirthdate(e.target.value)} placeholder="YYYY-MM-DD" />
        </Field>
      </div>
      <div className="field-row">
        <Field label="Reminders" help="One per line.">
          <textarea rows={4} value={reminders} onChange={(e) => setReminders(e.target.value)} />
        </Field>
        <Field label="Major preferences" help="One per line.">
          <textarea rows={4} value={preferences} onChange={(e) => setPreferences(e.target.value)} />
        </Field>
      </div>
      <button className="primary" onClick={save}>
        {saved ? "Saved" : "Save profile"}
      </button>
    </Section>
  );
}

export function MemoryView() {
  const { data, error, reload } = useAsync(() => api.listMemories());
  const [text, setText] = useState("");
  const [tags, setTags] = useState("");

  const add = async () => {
    if (!text.trim()) return;
    await api.addMemory(text, tags);
    setText("");
    setTags("");
    reload();
  };

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Memory</h2>
          <p>Your profile is always in context; other facts are recalled by relevance.</p>
        </div>
        <span className="mono faint" style={{ fontSize: 10 }}>{data?.length ?? 0} memories</span>
      </div>

      <ProfileEditor />

      {error && <Notice kind="error">{error}</Notice>}

      <div style={{ display: "flex", gap: 8, marginBottom: 18, maxWidth: 720 }}>
        <input
          value={text}
          placeholder="A fact or preference to remember…"
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
        />
        <input
          value={tags}
          placeholder="tags"
          style={{ width: 140 }}
          onChange={(e) => setTags(e.target.value)}
        />
        <button className="primary" onClick={add}>
          Remember
        </button>
      </div>

      <div className="settings-group" style={{ maxWidth: 820 }}>
        <div className="subtle-list">
          {data?.length === 0 && (
            <div className="settings-group-body faint" style={{ fontSize: 12.5 }}>
              Nothing remembered yet.
            </div>
          )}
          {data?.map((m) => (
            <div key={m.id} className="subtle-row" style={{ padding: "10px 18px" }}>
              <div>
                <div>
                  {m.pinned && <span className="chip sage" style={{ marginRight: 6 }}>pinned</span>}
                  {m.text}
                </div>
                <div className="mono faint" style={{ fontSize: 10 }}>
                  {m.tags ? `#${m.tags} · ` : ""}
                  {new Date(m.createdAt).toLocaleString()}
                </div>
              </div>
              <span style={{ display: "flex", gap: 4 }}>
                <button
                  className="ghost"
                  title={m.pinned ? "Unpin" : "Always load this memory"}
                  onClick={async () => {
                    await api.pinMemory(m.id, !m.pinned);
                    reload();
                  }}
                >
                  {m.pinned ? "unpin" : "pin"}
                </button>
                <button
                  className="ghost danger"
                  onClick={async () => {
                    await api.deleteMemory(m.id);
                    reload();
                  }}
                >
                  forget
                </button>
              </span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
