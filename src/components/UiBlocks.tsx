import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import { Markdown } from "./Markdown";

export type Block =
  | { type: "md"; text: string }
  | { type: "ui"; kind: string; data: Record<string, unknown>; raw: string };

const UI_FENCE = /```ui:([a-z-]+)[ \t]*\r?\n([\s\S]*?)```/g;

export function parseBlocks(text: string): Block[] {
  const out: Block[] = [];
  let lastIndex = 0;
  for (const match of text.matchAll(UI_FENCE)) {
    const index = match.index ?? 0;
    if (index > lastIndex) out.push({ type: "md", text: text.slice(lastIndex, index) });
    try {
      out.push({ type: "ui", kind: match[1], data: JSON.parse(match[2]), raw: match[0] });
    } catch {
      out.push({ type: "md", text: match[0] });
    }
    lastIndex = index + match[0].length;
  }
  if (lastIndex < text.length) out.push({ type: "md", text: text.slice(lastIndex) });
  return out;
}

interface BodyProps {
  text: string;
  onPrompt?: (text: string) => void;
}

export function MessageBody({ text, onPrompt }: BodyProps) {
  const blocks = useMemo(() => parseBlocks(text), [text]);
  return (
    <>
      {blocks.map((block, i) =>
        block.type === "md" ? (
          <Markdown key={i} text={block.text} />
        ) : (
          <UiBlock key={i} block={block} onPrompt={onPrompt} />
        )
      )}
    </>
  );
}

function UiBlock({
  block,
  onPrompt,
}: {
  block: Extract<Block, { type: "ui" }>;
  onPrompt?: (text: string) => void;
}) {
  const d = block.data;
  switch (block.kind) {
    case "card":
      return <CardBlock data={d} onPrompt={onPrompt} />;
    case "calendar":
      return <CalendarBlock data={d} />;
    case "email":
      return <EmailBlock data={d} />;
    case "question":
      return <QuestionBlock data={d} onPrompt={onPrompt} />;
    case "quiz":
      return <QuizBlock data={d} />;
    case "timer":
      return <TimerBlock data={d} />;
    case "chart":
      return <ChartBlock data={d} />;
    case "graphic":
      return <GraphicBlock data={d} />;
    case "media":
      return <MediaBlock data={d} />;
    default:
      return (
        <div className="ui-block">
          <div className="ui-label">unknown block · {block.kind}</div>
          <pre style={{ whiteSpace: "pre-wrap", fontSize: 11 }}>{block.raw}</pre>
        </div>
      );
  }
}

const str = (v: unknown, fallback = ""): string => (typeof v === "string" ? v : fallback);
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);

function CardBlock({
  data,
  onPrompt,
}: {
  data: Record<string, unknown>;
  onPrompt?: (text: string) => void;
}) {
  const actions = arr(data.actions) as Record<string, unknown>[];
  return (
    <div className="ui-block card-block">
      <div className="ui-card-title">{str(data.title, "Card")}</div>
      {str(data.subtitle) && <div className="ui-card-sub">{str(data.subtitle)}</div>}
      {str(data.body) && <div className="ui-card-body">{str(data.body)}</div>}
      {actions.length > 0 && (
        <div className="ui-actions">
          {actions.map((a, i) => (
            <button
              key={i}
              onClick={() => onPrompt?.(str(a.prompt, str(a.label)))}
              disabled={!onPrompt}
            >
              {str(a.label, "Action")}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function CalendarBlock({ data }: { data: Record<string, unknown> }) {
  const month = str(data.month, new Date().toISOString().slice(0, 7));
  const events = arr(data.events) as { date?: string; title?: string }[];
  const [year, mon] = month.split("-").map(Number);
  const first = new Date(year, (mon || 1) - 1, 1);
  const daysInMonth = new Date(year, mon || 1, 0).getDate();
  const leading = (first.getDay() + 6) % 7;
  const cells: (number | null)[] = [
    ...Array.from({ length: leading }, () => null),
    ...Array.from({ length: daysInMonth }, (_, i) => i + 1),
  ];
  const byDay = new Map<number, string[]>();
  for (const e of events) {
    const date = str(e.date);
    if (date.startsWith(month)) {
      const day = Number(date.slice(8, 10));
      byDay.set(day, [...(byDay.get(day) ?? []), str(e.title)]);
    }
  }
  const monthLabel = first.toLocaleString(undefined, { month: "long", year: "numeric" });
  return (
    <div className="ui-block">
      <div className="ui-card-title">{monthLabel}</div>
      <div className="calendar-grid">
        {["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map((d) => (
          <div key={d} className="calendar-head">{d}</div>
        ))}
        {cells.map((day, i) => (
          <div key={i} className={`calendar-cell ${day && byDay.has(day) ? "has-event" : ""}`}>
            {day && (
              <>
                <span>{day}</span>
                {byDay.get(day) && (
                  <span className="calendar-dot" title={byDay.get(day)!.join(", ")} />
                )}
              </>
            )}
          </div>
        ))}
      </div>
      {events.length > 0 && (
        <div className="calendar-events">
          {events.map((e, i) => (
            <div key={i} className="mono" style={{ fontSize: 11 }}>
              {str(e.date)} · {str(e.title)}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function EmailBlock({ data }: { data: Record<string, unknown> }) {
  const to = str(data.to);
  const subject = str(data.subject);
  const body = str(data.body);
  const [copied, setCopied] = useState(false);
  const mailto = `mailto:${encodeURIComponent(to)}?subject=${encodeURIComponent(
    subject
  )}&body=${encodeURIComponent(body)}`;
  return (
    <div className="ui-block">
      <div className="ui-label">email draft</div>
      <div className="email-field">
        <span>To</span>
        <input value={to} readOnly />
      </div>
      <div className="email-field">
        <span>Subject</span>
        <input value={subject} readOnly />
      </div>
      <textarea className="email-body" value={body} readOnly rows={Math.min(12, body.split("\n").length + 2)} />
      <div className="ui-actions">
        <button
          onClick={async () => {
            await navigator.clipboard.writeText(`To: ${to}\nSubject: ${subject}\n\n${body}`);
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          }}
        >
          {copied ? "Copied" : "Copy draft"}
        </button>
        <a href={mailto} className="ui-link-button">
          Open in mail app
        </a>
      </div>
    </div>
  );
}

function QuestionBlock({
  data,
  onPrompt,
}: {
  data: Record<string, unknown>;
  onPrompt?: (text: string) => void;
}) {
  const options = arr(data.options) as Record<string, unknown>[];
  const multiple = Boolean(data.multiple);
  const [selected, setSelected] = useState<string[]>([]);
  const toggle = (label: string) =>
    setSelected((prev) =>
      multiple ? (prev.includes(label) ? prev.filter((l) => l !== label) : [...prev, label]) : [label]
    );
  return (
    <div className="ui-block">
      <div className="ui-card-title">{str(data.question, "Question")}</div>
      <div className="question-options">
        {options.map((o, i) => {
          const label = str(o.label, `Option ${i + 1}`);
          return (
            <button
              key={i}
              className={`question-option ${selected.includes(label) ? "selected" : ""}`}
              onClick={() => toggle(label)}
            >
              <div>{label}</div>
              {str(o.description) && <div className="faint q-desc">{str(o.description)}</div>}
            </button>
          );
        })}
      </div>
      <div className="ui-actions">
        <button
          className="primary"
          disabled={selected.length === 0 || !onPrompt}
          onClick={() => onPrompt?.(selected.join(", "))}
        >
          Answer
        </button>
      </div>
    </div>
  );
}

function QuizBlock({ data }: { data: Record<string, unknown> }) {
  const questions = arr(data.questions) as Record<string, unknown>[];
  const [answers, setAnswers] = useState<Record<number, number>>({});
  const correct = questions.filter((q, i) => answers[i] === Number(q.answer)).length;
  return (
    <div className="ui-block">
      <div className="ui-label">
        quiz · {correct}/{questions.length} correct
      </div>
      {questions.map((q, qi) => {
        const options = arr(q.options).map((o) => str(o));
        const answer = Number(q.answer);
        const picked = answers[qi];
        return (
          <div key={qi} style={{ marginBottom: 14 }}>
            <div className="ui-card-title" style={{ fontSize: 14 }}>
              {qi + 1}. {str(q.question)}
            </div>
            <div className="question-options">
              {options.map((o, oi) => {
                const state =
                  picked === undefined ? "" : oi === answer ? "correct" : picked === oi ? "wrong" : "";
                return (
                  <button
                    key={oi}
                    className={`question-option ${state}`}
                    onClick={() => picked === undefined && setAnswers({ ...answers, [qi]: oi })}
                  >
                    {o}
                  </button>
                );
              })}
            </div>
          </div>
        );
      })}
    </div>
  );
}

function TimerBlock({ data }: { data: Record<string, unknown> }) {
  const total = Math.max(1, Number(data.seconds) || 60);
  const [remaining, setRemaining] = useState(total);
  const [running, setRunning] = useState(false);
  useEffect(() => {
    if (!running) return;
    const id = setInterval(() => {
      setRemaining((r) => {
        if (r <= 1) {
          setRunning(false);
          return 0;
        }
        return r - 1;
      });
    }, 1000);
    return () => clearInterval(id);
  }, [running]);
  const mm = String(Math.floor(remaining / 60)).padStart(2, "0");
  const ss = String(remaining % 60).padStart(2, "0");
  const pct = (remaining / total) * 100;
  return (
    <div className="ui-block">
      <div className="ui-label">{str(data.label, "timer")}</div>
      <div className="timer-display mono">
        {mm}:{ss}
      </div>
      <div className="timer-track">
        <div className="timer-fill" style={{ width: `${pct}%` }} />
      </div>
      <div className="ui-actions">
        <button onClick={() => setRunning((r) => !r)} disabled={remaining === 0}>
          {running ? "Pause" : "Start"}
        </button>
        <button
          onClick={() => {
            setRunning(false);
            setRemaining(total);
          }}
        >
          Reset
        </button>
      </div>
    </div>
  );
}

function ChartBlock({ data }: { data: Record<string, unknown> }) {
  const type = str(data.type, "bar");
  const labels = arr(data.labels).map((l) => str(l));
  const values = arr(data.values).map((v) => Number(v) || 0);
  const max = Math.max(1, ...values);
  const W = 420;
  const H = 180;
  const pad = 24;
  const innerW = W - pad * 2;
  const innerH = H - pad * 2;

  let shape = <></>;
  if (type === "pie") {
    const total = values.reduce((a, b) => a + b, 0) || 1;
    let angle = -Math.PI / 2;
    const cx = W / 2;
    const cy = H / 2;
    const r = Math.min(W, H) / 2 - 12;
    shape = (
      <>
        {values.map((v, i) => {
          const slice = (v / total) * Math.PI * 2;
          const x1 = cx + r * Math.cos(angle);
          const y1 = cy + r * Math.sin(angle);
          const x2 = cx + r * Math.cos(angle + slice);
          const y2 = cy + r * Math.sin(angle + slice);
          const large = slice > Math.PI ? 1 : 0;
          const d = `M ${cx} ${cy} L ${x1} ${y1} A ${r} ${r} 0 ${large} 1 ${x2} ${y2} Z`;
          angle += slice;
          return <path key={i} d={d} fill={PALETTE[i % PALETTE.length]} stroke="#fff" strokeWidth={1} />;
        })}
      </>
    );
  } else if (type === "line") {
    const points = values
      .map((v, i) => {
        const x = pad + (innerW * i) / Math.max(1, values.length - 1);
        const y = pad + innerH - (innerH * v) / max;
        return `${x},${y}`;
      })
      .join(" ");
    shape = (
      <>
        <polyline points={points} fill="none" stroke="var(--clay)" strokeWidth={2} />
        {values.map((v, i) => {
          const x = pad + (innerW * i) / Math.max(1, values.length - 1);
          const y = pad + innerH - (innerH * v) / max;
          return <circle key={i} cx={x} cy={y} r={3} fill="var(--ink)" />;
        })}
      </>
    );
  } else {
    const bw = innerW / Math.max(1, values.length) * 0.6;
    shape = (
      <>
        {values.map((v, i) => {
          const x = pad + (innerW * (i + 0.2)) / values.length;
          const h = (innerH * v) / max;
          return (
            <rect key={i} x={x} y={pad + innerH - h} width={bw} height={h} fill="var(--clay)" />
          );
        })}
      </>
    );
  }

  return (
    <div className="ui-block">
      {str(data.title) && <div className="ui-card-title">{str(data.title)}</div>}
      <svg viewBox={`0 0 ${W} ${H}`} style={{ width: "100%", maxWidth: W }}>
        <line x1={pad} y1={pad + innerH} x2={W - pad} y2={pad + innerH} stroke="var(--line-strong)" />
        {shape}
        {type !== "pie" &&
          labels.map((l, i) => (
            <text
              key={i}
              x={pad + (innerW * (i + 0.5)) / labels.length}
              y={H - 6}
              textAnchor="middle"
              fontSize={9}
              fill="var(--ink-faint)"
            >
              {l.length > 8 ? l.slice(0, 8) : l}
            </text>
          ))}
      </svg>
      {type === "pie" && (
        <div style={{ display: "flex", gap: 10, flexWrap: "wrap", marginTop: 6 }}>
          {labels.map((l, i) => (
            <span key={i} className="mono" style={{ fontSize: 10 }}>
              <span
                style={{
                  display: "inline-block",
                  width: 8,
                  height: 8,
                  background: PALETTE[i % PALETTE.length],
                  marginRight: 4,
                }}
              />
              {l} · {values[i]}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

const PALETTE = ["#a4583f", "#6b7a5e", "#1f1d1a", "#c07a5f", "#8a857c", "#cfccc2"];

function GraphicBlock({ data }: { data: Record<string, unknown> }) {
  const svg = sanitizeSvg(str(data.svg));
  if (!svg) {
    return (
      <div className="ui-block">
        <div className="ui-label">graphic</div>
        <div className="faint" style={{ fontSize: 12 }}>No SVG provided.</div>
      </div>
    );
  }
  return (
    <div className="ui-block" dangerouslySetInnerHTML={{ __html: svg }} />
  );
}

export function sanitizeSvg(svg: string): string {
  return svg
    .replace(/<script[\s\S]*?<\/script>/gi, "")
    .replace(/\son\w+\s*=\s*("[^"]*"|'[^']*')/gi, "")
    .replace(/javascript:/gi, "");
}

/// Show a local image, video or audio file from the user's computer.
function MediaBlock({ data }: { data: Record<string, unknown> }) {
  const path = str(data.path);
  const [src, setSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!path) return;
    let cancelled = false;
    api
      .filesMedia(path)
      .then((url) => {
        if (!cancelled) setSrc(url);
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [path]);
  const isVideo = src?.startsWith("data:video");
  const isAudio = src?.startsWith("data:audio");
  return (
    <div className="ui-block">
      <div className="ui-label">media · {path}</div>
      {error && <div className="notice error">{error}</div>}
      {src && isVideo && <video src={src} controls style={{ maxWidth: "100%" }} />}
      {src && isAudio && <audio src={src} controls style={{ width: "100%" }} />}
      {src && !isVideo && !isAudio && (
        <img src={src} alt={path} style={{ maxWidth: "100%" }} />
      )}
    </div>
  );
}
