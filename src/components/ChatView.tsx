import { useEffect, useRef, useState } from "react";
import { api, type Message } from "../api";
import { ArtifactPanel, extractArtifacts } from "./Artifacts";
import { MessageBody } from "./UiBlocks";

export type LiveItem =
  | { type: "text"; text: string }
  | { type: "tool"; name: string; phase: string; detail: Record<string, unknown>; at: number };

interface Props {
  messages: Message[];
  live: LiveItem[];
  running: boolean;
  draft?: string;
  onDraftConsumed?: () => void;
  onSend: (text: string, model: string | null, images: string[]) => void;
  onCancel: () => void;
  onRegenerate: (model: string | null) => void;
  onEditMessage: (message: Message, text: string) => void;
  onReact: (message: Message, emoji: string) => void;
}

export const REACTIONS = ["👍", "❤️", "🎯", "😂"];

const SUGGESTIONS = [
  { tag: "web", text: "Summarize https://en.wikipedia.org/wiki/Wabi-sabi" },
  { tag: "memory", text: "My name is Alex. Remember my birthday is June 3rd." },
  { tag: "agent", text: "Search for Tauri 2 release notes and list the top 3 changes." },
  { tag: "life", text: "Give me a daily overview: what should I focus on today?" },
];

function ToolCard({
  name,
  phase,
  detail,
}: {
  name: string;
  phase: string;
  detail: Record<string, unknown>;
}) {
  const result = typeof detail.result === "string" ? detail.result : "";
  const args = typeof detail.arguments === "string" ? detail.arguments : "";
  return (
    <details className={`tool-card ${phase}`}>
      <summary>
        <span className={`tool-dot ${phase}`} />
        <span className="mono">{name}</span>
        <span className="faint mono" style={{ fontSize: 10 }}>
          {phase === "start" ? "running…" : phase === "error" ? "failed" : "done"}
        </span>
      </summary>
      {args && (
        <>
          <div className="mono faint" style={{ fontSize: 9.5, marginTop: 6 }}>ARGS</div>
          <pre>{args}</pre>
        </>
      )}
      {result && (
        <>
          <div className="mono faint" style={{ fontSize: 9.5, marginTop: 6 }}>RESULT</div>
          <pre>{result}</pre>
        </>
      )}
    </details>
  );
}

export function ChatView({
  messages,
  live,
  running,
  draft,
  onDraftConsumed,
  onSend,
  onCancel,
  onRegenerate,
  onEditMessage,
  onReact,
}: Props) {
  const [text, setText] = useState("");
  const [images, setImages] = useState<string[]>([]);
  const [model, setModel] = useState<string>("");
  const [models, setModels] = useState<string[]>([]);
  const [editing, setEditing] = useState<Message | null>(null);
  const [editText, setEditText] = useState("");
  const [artifactsOpen, setArtifactsOpen] = useState(false);
  const taRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (draft) {
      setText(draft);
      onDraftConsumed?.();
      taRef.current?.focus();
    }
  }, [draft, onDraftConsumed]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      const picks: string[] = [];
      try {
        const remote = await api.listModels();
        for (const m of remote) {
          if (m.id) picks.push(m.provider === "lmstudio" ? `lmstudio:${m.id}` : m.id);
        }
      } catch {
        /* provider may be unreachable */
      }
      try {
        const local = await api.lmstudioModels();
        for (const m of local) picks.push(`lmstudio:${m.id}`);
      } catch {
        /* LM Studio may be offline */
      }
      if (!cancelled) setModels(Array.from(new Set(picks)));
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const artifacts = extractArtifacts(messages);
  const hasMessages = messages.length > 0 || live.length > 0;
  const lastAssistantId = [...messages].reverse().find((m) => m.role === "assistant")?.id;

  const submit = () => {
    const trimmed = text.trim();
    if (!trimmed && images.length === 0) return;
    onSend(trimmed, model || null, images);
    setText("");
    setImages([]);
    if (taRef.current) taRef.current.style.height = "auto";
  };

  const onFile = (file: File) => {
    const reader = new FileReader();
    reader.onload = () => setImages((prev) => [...prev, String(reader.result)]);
    reader.readAsDataURL(file);
  };

  return (
    <div className="chat">
      <div className="chat-body-row">
        <div className="chat-column">
          <div className="messages">
            {!hasMessages && (
              <div className="empty">
                <h1>Quiet tools, sharp work.</h1>
                <p>
                  Your daily-life agent. Chat, browse the web, work with files, schedule reminders
                  and let it act on its own — all through your own API keys, all stored locally.
                </p>
                <div className="suggestions">
                  {SUGGESTIONS.map((s) => (
                    <button key={s.text} className="suggestion" onClick={() => setText(s.text)}>
                      <span className="mono">{s.tag}</span>
                      {s.text}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {messages.map((m) => (
              <div key={m.id} className={`msg ${m.role}`}>
                <div className="msg-role">
                  {m.role === "assistant" ? "sabaguy" : m.role}
                  <span className="faint"> · {new Date(m.createdAt).toLocaleTimeString()}</span>
                  {m.reactions && <span className="reaction-chips">{m.reactions}</span>}
                </div>

                {editing?.id === m.id ? (
                  <div className="edit-box">
                    <textarea
                      value={editText}
                      rows={Math.min(8, editText.split("\n").length + 1)}
                      onChange={(e) => setEditText(e.target.value)}
                    />
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        className="primary"
                        onClick={() => {
                          onEditMessage(m, editText);
                          setEditing(null);
                        }}
                      >
                        Save & resend
                      </button>
                      <button onClick={() => setEditing(null)}>Cancel</button>
                    </div>
                  </div>
                ) : m.role === "tool" ? (
                  <ToolCard
                    name="tool result"
                    phase="done"
                    detail={{ result: m.content.slice(0, 1200) }}
                  />
                ) : (
                  <div className="msg-body">
                    {m.content ? (
                      <MessageBody text={m.content} onPrompt={(t) => setText(t)} />
                    ) : (
                      <span className="faint">(tool calls)</span>
                    )}
                  </div>
                )}

                <div className="msg-actions">
                  <button onClick={() => navigator.clipboard.writeText(m.content)}>copy</button>
                  {m.role === "user" && (
                    <button
                      onClick={() => {
                        setEditing(m);
                        setEditText(m.content);
                      }}
                    >
                      edit
                    </button>
                  )}
                  {m.role === "assistant" && m.id === lastAssistantId && (
                    <button onClick={() => onRegenerate(model || null)}>regenerate</button>
                  )}
                  {REACTIONS.map((emoji) => (
                    <button
                      key={emoji}
                      className="reaction"
                      onClick={() => onReact(m, emoji)}
                      title="React"
                    >
                      {emoji}
                    </button>
                  ))}
                </div>
              </div>
            ))}

            {live.map((item, i) =>
              item.type === "text" ? (
                <div key={`live-${i}`} className="msg assistant">
                  <div className="msg-role">
                    sabaguy <span className="faint">· streaming</span>
                  </div>
                  <div className="msg-body">
                    <MessageBody text={item.text} onPrompt={(t) => setText(t)} />
                  </div>
                </div>
              ) : (
                <ToolCard key={`live-${i}`} name={item.name} phase={item.phase} detail={item.detail} />
              )
            )}
            {running && !live.some((l) => l.type === "text") && (
              <div className="msg assistant">
                <div className="msg-role">
                  sabaguy <span className="faint">· thinking</span>
                </div>
                <div className="spinner-line" style={{ width: 220 }} />
              </div>
            )}
          </div>

          <div className="composer">
            <div className="composer-box">
              {images.length > 0 && (
                <div style={{ display: "flex", gap: 8, padding: "10px 12px 0", flexWrap: "wrap" }}>
                  {images.map((img, i) => (
                    <div key={i} style={{ position: "relative" }}>
                      <img
                        src={img}
                        alt="attachment"
                        style={{ height: 54, border: "1px solid var(--line-strong)" }}
                      />
                      <button
                        className="ghost"
                        onClick={() => setImages((prev) => prev.filter((_, j) => j !== i))}
                        style={{ position: "absolute", top: -8, right: -8, padding: "0 5px", fontSize: 10 }}
                      >
                        ×
                      </button>
                    </div>
                  ))}
                </div>
              )}
              <textarea
                ref={taRef}
                value={text}
                placeholder="Ask, act, or point at a URL…"
                onChange={(e) => {
                  setText(e.target.value);
                  e.target.style.height = "auto";
                  e.target.style.height = Math.min(e.target.scrollHeight, 220) + "px";
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey) {
                    e.preventDefault();
                    if (!running) submit();
                  }
                }}
              />
              <div className="composer-bar">
                <input
                  ref={fileRef}
                  type="file"
                  accept="image/*"
                  hidden
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) onFile(f);
                    e.target.value = "";
                  }}
                />
                <button className="ghost" onClick={() => fileRef.current?.click()} title="Attach image">
                  image
                </button>
                <select
                  className="cat-select"
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                  title="Model for this conversation"
                >
                  <option value="">auto</option>
                  {models.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
                {artifacts.length > 0 && (
                  <button className="ghost" onClick={() => setArtifactsOpen((v) => !v)}>
                    artifacts · {artifacts.length}
                  </button>
                )}
                <span style={{ flex: 1 }} />
                <span className="hint">
                  <span className="kbd">enter</span> send · <span className="kbd">shift+enter</span> newline
                </span>
                {running ? (
                  <button className="danger" onClick={onCancel}>
                    Stop
                  </button>
                ) : (
                  <button className="primary" onClick={submit} disabled={!text.trim() && images.length === 0}>
                    Send
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>

        {artifactsOpen && artifacts.length > 0 && (
          <ArtifactPanel artifacts={artifacts} onClose={() => setArtifactsOpen(false)} />
        )}
      </div>
    </div>
  );
}
