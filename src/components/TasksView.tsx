import { useState } from "react";
import { api, type ScheduledTask, type TaskSchedule } from "../api";
import { useAsync } from "../hooks";
import { Chip, Field, Notice } from "./ui";

function describe(schedule: TaskSchedule): string {
  switch (schedule.kind) {
    case "once":
      return `once · ${new Date(schedule.at).toLocaleString()}`;
    case "daily":
      return `daily · ${schedule.time}`;
    case "weekly": {
      const days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
      return `weekly · ${days[schedule.weekday] ?? "Mon"} ${schedule.time}`;
    }
    case "interval":
      return `every ${schedule.minutes} min`;
  }
}

const PRESETS = [
  { label: "Daily overview", title: "Daily overview", prompt: "Give me my daily overview: check my profile reminders, list today's scheduled tasks, summarize active threads, and suggest 3 priorities. Keep it short.", kind: "daily", time: "08:30" },
  { label: "Weekly review", title: "Weekly review", prompt: "Summarize my week and suggest next week's focus.", kind: "weekly", weekday: 0, time: "18:00" },
  { label: "Hourly check", title: "Hourly check", prompt: "Check for anything that needs my attention right now.", kind: "interval", minutes: 60 },
];

export function TasksView() {
  const { data, error, reload, setData } = useAsync(() => api.tasksList());
  const [title, setTitle] = useState("");
  const [prompt, setPrompt] = useState("");
  const [kind, setKind] = useState<"once" | "daily" | "weekly" | "interval">("daily");
  const [at, setAt] = useState("");
  const [time, setTime] = useState("09:00");
  const [weekday, setWeekday] = useState(0);
  const [minutes, setMinutes] = useState(60);
  const [busy, setBusy] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  const create = async (payload: Record<string, unknown>) => {
    setBusy(true);
    setFormError(null);
    try {
      setData(
        await api.taskCreate({
          kind,
          at: at ? new Date(at).toISOString() : "",
          time,
          weekday,
          minutes,
          ...payload,
        })
      );
      setTitle("");
      setPrompt("");
    } catch (e) {
      setFormError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div>
      <div className="section-head">
        <div>
          <h2>Tasks</h2>
          <p>
            Scheduled prompts that run on their own: reminders, daily overviews, recurring
            checks. Results land in a thread you can follow.
          </p>
        </div>
        <button onClick={reload}>Refresh</button>
      </div>

      {error && <Notice kind="error">{error}</Notice>}

      <div className="settings-group" style={{ maxWidth: 720 }}>
        <div className="settings-group-head">
          <h2>New task</h2>
          <span className="mono faint" style={{ fontSize: 10 }}>runs in the background</span>
        </div>
        <div className="settings-group-body">
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 12 }}>
            {PRESETS.map((p) => (
              <button
                key={p.label}
                onClick={() =>
                  create({ title: p.title, prompt: p.prompt, kind: p.kind, time: p.time ?? "09:00", weekday: p.weekday ?? 0, minutes: p.minutes ?? 60 })
                }
                disabled={busy}
              >
                {p.label}
              </button>
            ))}
          </div>
          <div className="field-row">
            <Field label="Title">
              <input value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Daily overview" />
            </Field>
            <Field label="Schedule">
              <select value={kind} onChange={(e) => setKind(e.target.value as typeof kind)}>
                <option value="daily">Daily at a time</option>
                <option value="weekly">Weekly</option>
                <option value="interval">Every N minutes</option>
                <option value="once">Once at a date</option>
              </select>
            </Field>
          </div>
          {kind === "once" && (
            <Field label="When (local time)">
              <input type="datetime-local" value={at} onChange={(e) => setAt(e.target.value)} />
            </Field>
          )}
          {(kind === "daily" || kind === "weekly") && (
            <div className="field-row">
              {kind === "weekly" && (
                <Field label="Weekday">
                  <select value={weekday} onChange={(e) => setWeekday(Number(e.target.value))}>
                    {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((d, i) => (
                      <option key={d} value={i}>{d}</option>
                    ))}
                  </select>
                </Field>
              )}
              <Field label="Time (HH:MM)">
                <input type="time" value={time} onChange={(e) => setTime(e.target.value)} />
              </Field>
            </div>
          )}
          {kind === "interval" && (
            <Field label="Every N minutes">
              <input type="number" min={1} value={minutes} onChange={(e) => setMinutes(Number(e.target.value))} />
            </Field>
          )}
          <Field label="What should it do?">
            <textarea rows={3} value={prompt} onChange={(e) => setPrompt(e.target.value)} placeholder="Prepare my daily overview…" />
          </Field>
          {formError && <Notice kind="error">{formError}</Notice>}
          <button
            className="primary"
            disabled={busy || !title.trim() || !prompt.trim()}
            onClick={() => create({ title, prompt })}
          >
            Create task
          </button>
        </div>
      </div>

      <div className="settings-group" style={{ maxWidth: 720 }}>
        <div className="settings-group-head">
          <h2>Scheduled</h2>
          <span className="mono faint" style={{ fontSize: 10 }}>{data?.length ?? 0} tasks</span>
        </div>
        <div className="settings-group-body">
          {data?.length === 0 && (
            <div className="faint" style={{ fontSize: 12.5 }}>
              Nothing scheduled yet. Try a preset above or ask the agent to remind you.
            </div>
          )}
          {data?.map((t: ScheduledTask) => (
            <div key={t.id} className="subtle-row">
              <div>
                <div style={{ fontWeight: 500 }}>{t.title}</div>
                <div className="mono faint" style={{ fontSize: 10.5 }}>
                  {describe(t.schedule)}
                  {t.nextRun ? ` · next ${new Date(t.nextRun).toLocaleString()}` : " · paused"}
                </div>
                <div className="faint" style={{ fontSize: 11.5, marginTop: 2 }}>{t.prompt}</div>
              </div>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <Chip tone={t.enabled ? "sage" : undefined}>{t.enabled ? "on" : "off"}</Chip>
                <button onClick={async () => setData(await api.taskToggle(t.id, !t.enabled))}>
                  {t.enabled ? "Pause" : "Resume"}
                </button>
                <button className="danger" onClick={async () => setData(await api.taskDelete(t.id))}>
                  Delete
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
