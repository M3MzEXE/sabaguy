import { useEffect, useRef, useState } from "react";
import { api, type Message } from "../api";
import { ArtifactPanel, extractArtifacts } from "./Artifacts";
import { MessageBody } from "./UiBlocks";
import { startRecording, type Recorder } from "../audio";
import { speakWithKokoro, stopKokoro } from "../speech";

export type LiveItem =
  | { type: "text"; text: string }
  | { type: "tool"; name: string; phase: string; detail: Record<string, unknown>; at: number };

export interface TurnStats {
  tokensPerSec: number;
  model: string;
}

interface Props {
  conversationId: string;
  messages: Message[];
  live: LiveItem[];
  running: boolean;
  stats: TurnStats | null;
  draft?: string;
  onDraftConsumed?: () => void;
  onSend: (
    text: string,
    model: string | null,
    images: string[],
    audio: string[],
    thinking: string | null,
    forcePlan: boolean
  ) => void;
  onCancel: () => void;
  onCall?: () => void;
  onRegenerate: (model: string | null) => void;
  onEditMessage: (message: Message, text: string) => void;
  onReact: (message: Message, emoji: string) => void;
}

export const REACTIONS = ["👍", "❤️", "🎯", "😂"];

const THINKING_LEVELS = ["default", "off", "low", "medium", "max"];

const COMMANDS: { cmd: string; hint: string }[] = [
  { cmd: "/model", hint: "switch model for this conversation" },
  { cmd: "/think", hint: "reasoning depth: off, default, low, medium, max" },
  { cmd: "/plan", hint: "force a planning pass before answering" },
  { cmd: "/search", hint: "search the web for the rest of the line" },
  { cmd: "/file", hint: "open or edit a file by path" },
  { cmd: "/skill", hint: "run a skill by name" },
  { cmd: "/task", hint: "schedule a task: /task 09:00 daily overview" },
  { cmd: "/memory", hint: "remember the rest of the line" },
  { cmd: "/clear", hint: "clear the draft" },
];

const SUGGESTIONS = [
  { tag: "web", text: "Summarize https://en.wikipedia.org/wiki/Wabi-sabi" },
  { tag: "memory", text: "My name is Alex. Remember my birthday is June 3rd." },
  { tag: "agent", text: "Search for Tauri 2 release notes and list the top 3 changes." },
  { tag: "life", text: "Give me a daily overview: what should I focus on today?" },
];

const TEXT_EXTENSIONS = [
  ".txt", ".md", ".json", ".toml", ".yaml", ".yml", ".rs", ".ts", ".tsx", ".js", ".jsx",
  ".py", ".html", ".css", ".sql", ".ps1", ".sh", ".xml", ".csv", ".log", ".cfg", ".ini",
];

/// Pull a handful of frames out of a video so vision models can see it.
function extractVideoFrames(file: File): Promise<string[]> {
  return new Promise((resolve) => {
    const url = URL.createObjectURL(file);
    const video = document.createElement("video");
    video.src = url;
    video.muted = true;
    const frames: string[] = [];
    video.onloadedmetadata = () => {
      const canvas = document.createElement("canvas");
      const times = [0.1, 0.3, 0.5, 0.7, 0.9].map((f) => video.duration * f);
      let i = 0;
      video.onseeked = () => {
        canvas.width = video.videoWidth;
        canvas.height = video.videoHeight;
        canvas.getContext("2d")?.drawImage(video, 0, 0);
        if (canvas.width > 0) frames.push(canvas.toDataURL("image/jpeg", 0.82));
        i += 1;
        if (i < times.length) video.currentTime = times[i];
        else {
          URL.revokeObjectURL(url);
          resolve(frames);
        }
      };
      video.currentTime = times[0];
    };
    video.onerror = () => {
      URL.revokeObjectURL(url);
      resolve([]);
    };
  });
}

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
  conversationId,
  messages,
  live,
  running,
  stats,
  draft,
  onDraftConsumed,
  onSend,
  onCancel,
  onCall,
  onRegenerate,
  onEditMessage,
  onReact,
}: Props) {
  const [text, setText] = useState("");
  const [images, setImages] = useState<string[]>([]);
  const [files, setFiles] = useState<{ name: string; content: string }[]>([]);
  const [audio, setAudio] = useState<string[]>([]);
  const [recording, setRecording] = useState(false);
  const [speak, setSpeak] = useState(false);
  const spokenRef = useRef<number>(0);
  const [model, setModel] = useState<string>("");
  const [thinking, setThinking] = useState<string>("default");
  const [models, setModels] = useState<string[]>([]);
  const [editing, setEditing] = useState<Message | null>(null);
  const [editText, setEditText] = useState("");
  const [artifactsOpen, setArtifactsOpen] = useState(false);
  const taRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const stickRef = useRef(true);

  // Switching threads must not leave the edit box from another message open.
  useEffect(() => {
    setEditing(null);
  }, [conversationId]);

  // Follow streaming output unless the user scrolled up.
  useEffect(() => {
    const el = listRef.current;
    if (el && stickRef.current) el.scrollTop = el.scrollHeight;
  }, [messages, live]);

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

  useEffect(() => {
    if (!speak) return;
    const last = [...messages].reverse().find((m) => m.role === "assistant");
    if (last && last.id > spokenRef.current) {
      spokenRef.current = last.id;
      const clean = last.content
        .replace(/```[\s\S]*?```/g, " code block ")
        .replace(/[#*`>_\[\]()]/g, " ")
        .slice(0, 600);
      speakWithKokoro(clean);
    }
  }, [messages, speak]);

  const artifacts = extractArtifacts(messages);
  const hasMessages = messages.length > 0 || live.length > 0;
  const lastAssistantId = [...messages].reverse().find((m) => m.role === "assistant")?.id;
  const commandMatches =
    text.startsWith("/") && !text.includes(" ")
      ? COMMANDS.filter((c) => c.cmd.startsWith(text.toLowerCase()))
      : [];

  const recorderRef = useRef<Recorder | null>(null);

  const toggleRecording = async () => {
    if (recording) {
      setRecording(false);
      const wav = await recorderRef.current?.stop();
      recorderRef.current = null;
      if (wav) setAudio((prev) => [...prev, wav]);
      return;
    }
    try {
      stopKokoro(); // barge-in: talking stops the agent voice
      recorderRef.current = await startRecording();
      setRecording(true);
    } catch (e) {
      console.error("microphone unavailable", e);
    }
  };

  const submit = (forcePlan = false) => {
    let outgoing = text.trim();
    if (outgoing.startsWith("/")) {
      const [cmd, ...rest] = outgoing.split(" ");
      const arg = rest.join(" ").trim();
      switch (cmd) {
        case "/model":
          if (arg) setModel(arg);
          setText("");
          return;
        case "/think":
          if (THINKING_LEVELS.includes(arg)) setThinking(arg);
          setText("");
          return;
        case "/clear":
          setText("");
          setImages([]);
          setFiles([]);
          return;
        case "/plan":
          forcePlan = true;
          outgoing = arg;
          break;
        case "/search":
          outgoing = `Search the web for: ${arg}`;
          break;
        case "/file":
          outgoing = `Work with the file at ${arg}. Read it first, then do what I ask.`;
          break;
        case "/skill":
          outgoing = `Use the skill ${arg}`;
          break;
        case "/task":
          outgoing = `Schedule a task: ${arg}`;
          break;
        case "/memory":
          outgoing = `Remember this: ${arg}`;
          break;
        default:
          break;
      }
      if (!outgoing.trim() && images.length === 0) {
        setText("");
        return;
      }
    }
    const fileText = files
      .map((f) => `\n\nAttached file ${f.name}:\n\`\`\`\n${f.content}\n\`\`\``)
      .join("");
    if (!outgoing && images.length === 0 && !fileText) return;
    onSend(
      outgoing + fileText,
      model || null,
      images,
      audio,
      thinking === "default" ? null : thinking,
      forcePlan
    );
    setText("");
    setImages([]);
    setFiles([]);
    setAudio([]);
    if (taRef.current) taRef.current.style.height = "auto";
  };

  const onFile = (file: File) => {
    const reader = new FileReader();
    const isText =
      file.type.startsWith("text/") ||
      TEXT_EXTENSIONS.some((ext) => file.name.toLowerCase().endsWith(ext));
    if (file.type.startsWith("image/")) {
      reader.onload = () => setImages((prev) => [...prev, String(reader.result)]);
      reader.readAsDataURL(file);
    } else if (file.type.startsWith("video/")) {
      extractVideoFrames(file).then((frames) => setImages((prev) => [...prev, ...frames]));
    } else if (file.type.startsWith("audio/")) {
      reader.onload = () => setAudio((prev) => [...prev, String(reader.result)]);
      reader.readAsDataURL(file);
    } else if (isText) {
      reader.onload = () =>
        setFiles((prev) => [...prev, { name: file.name, content: String(reader.result).slice(0, 200_000) }]);
      reader.readAsText(file);
    }
  };

  return (
    <div className="chat">
      <div className="chat-body-row">
        <div className="chat-column">
          <div
        className="messages"
        ref={listRef}
        onScroll={() => {
          const el = listRef.current;
          if (!el) return;
          stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 140;
        }}
      >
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

            {messages.map((m) => {
              const toolMeta = (m.toolCalls ?? null) as { name?: string; arguments?: string } | null;
              return (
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
                      name={toolMeta?.name ?? "tool result"}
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
                      {Array.isArray(m.attachments) && m.attachments.length > 0 && (
                        <div className="msg-attachments">
                          {m.attachments.map((src, i) =>
                            String(src).startsWith("data:image") ? (
                              <img key={i} src={String(src)} alt="attachment" />
                            ) : (
                              <span key={i} className="chip">attachment {i + 1}</span>
                            )
                          )}
                        </div>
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
              );
            })}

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
            {!running && stats && (
              <div className="turn-stats mono">
                {stats.tokensPerSec} tok/s · {stats.model}
              </div>
            )}
          </div>

          <div
        className="composer"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          for (const file of Array.from(e.dataTransfer.files)) onFile(file);
        }}
      >
            <div className="composer-box">
              {(images.length > 0 || files.length > 0) && (
                <div className="composer-attachments">
                  {images.map((img, i) => (
                    <div key={`img-${i}`} style={{ position: "relative" }}>
                      <img src={img} alt="attachment" className="attach-thumb" />
                      <button
                        className="ghost attach-remove"
                        onClick={() => setImages((prev) => prev.filter((_, j) => j !== i))}
                      >
                        ×
                      </button>
                    </div>
                  ))}
                  {audio.map((_clip, i) => (
                    <span key={`audio-${i}`} className="chip">
                      voice note {i + 1}
                      <button
                        className="ghost"
                        style={{ padding: "0 4px", marginLeft: 4 }}
                        onClick={() => setAudio((prev) => prev.filter((_, j) => j !== i))}
                      >
                        ×
                      </button>
                    </span>
                  ))}
                  {files.map((f, i) => (
                    <span key={`file-${i}`} className="chip">
                      {f.name}
                      <button
                        className="ghost"
                        style={{ padding: "0 4px", marginLeft: 4 }}
                        onClick={() => setFiles((prev) => prev.filter((_, j) => j !== i))}
                      >
                        ×
                      </button>
                    </span>
                  ))}
                </div>
              )}
              <textarea
                ref={taRef}
                value={text}
                placeholder="Ask, act, or type / for commands…"
                onChange={(e) => {
                  setText(e.target.value);
                  e.target.style.height = "auto";
                  e.target.style.height = Math.min(e.target.scrollHeight, 220) + "px";
                }}
                onPaste={(e) => {
                  for (const item of Array.from(e.clipboardData.items)) {
                    if (item.type.startsWith("image/")) {
                      const file = item.getAsFile();
                      if (file) onFile(file);
                    }
                  }
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey) {
                    // Do not send while an IME is composing (CJK input).
                    if ((e.nativeEvent as KeyboardEvent).isComposing) return;
                    e.preventDefault();
                    if (!running) submit();
                  }
                  if (e.key === "Tab" && commandMatches.length > 0) {
                    e.preventDefault();
                    setText(commandMatches[0].cmd + " ");
                  }
                }}
              />
              {commandMatches.length > 0 && (
                <div className="command-palette">
                  {commandMatches.map((c) => (
                    <button key={c.cmd} onClick={() => setText(c.cmd + " ")}>
                      <span className="mono">{c.cmd}</span>
                      <span className="faint">{c.hint}</span>
                    </button>
                  ))}
                </div>
              )}
              <div className="composer-bar">
                <input
                  ref={fileRef}
                  type="file"
                  hidden
                  accept="image/*,video/*,audio/*,text/*,.md,.json,.toml,.yaml,.yml,.rs,.ts,.tsx,.js,.jsx,.py,.html,.css,.sql,.ps1,.sh,.xml,.csv,.log,.ini,.cfg"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) onFile(f);
                    e.target.value = "";
                  }}
                />
                <button className="ghost" onClick={() => fileRef.current?.click()} title="Attach an image, video, audio or text file">
                  attach
                </button>
                <button
                  className={`ghost ${recording ? "danger" : ""}`}
                  onClick={toggleRecording}
                  title="Record a voice message (transcribed by an audio-capable model)"
                >
                  {recording ? "stop" : "mic"}
                </button>
                <button
                  className={`ghost ${speak ? "active" : ""}`}
                  onClick={() => setSpeak((v) => !v)}
                  title="Speak assistant replies aloud"
                >
                  speak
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
                <select
                  className="cat-select"
                  value={thinking}
                  onChange={(e) => setThinking(e.target.value)}
                  title="Reasoning depth (models that support it)"
                >
                  {THINKING_LEVELS.map((l) => (
                    <option key={l} value={l}>
                      think:{l}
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
                  <span className="kbd">enter</span> send · <span className="kbd">/</span> commands
                </span>
                {running ? (
                  <button className="icon-button danger" onClick={onCancel} title="Stop">
                    <StopIcon />
                  </button>
                ) : (
                  <button
                    className="icon-button primary"
                    onClick={() => submit()}
                    disabled={!text.trim() && images.length === 0 && files.length === 0}
                    title="Send"
                  >
                    <SendIcon />
                  </button>
                )}
                {onCall && (
                  <button className="icon-button" onClick={onCall} title="Start a call with the agent">
                    <CallIcon />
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
const SendIcon = () => (
  <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
    <path
      d="M8 13V3M3.5 7.5 8 3l4.5 4.5"
      stroke="currentColor"
      strokeWidth="1.6"
      fill="none"
      strokeLinecap="square"
    />
  </svg>
);

const StopIcon = () => (
  <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
    <rect x="3" y="3" width="10" height="10" fill="currentColor" />
  </svg>
);

const CallIcon = () => (
  <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
    <path
      d="M3.2 2.2c.9 0 1.6.9 2 1.9.3.8-.2 1.4-.7 1.9 1 2 2.5 3.5 4.5 4.5.5-.5 1.1-1 1.9-.7 1 .4 1.9 1.1 1.9 2 0 1.1-1.1 2-2.4 2C6.1 13.8 2.2 9.9 2.2 5.6c0-1.3.9-2.4 2-2.4z"
      stroke="currentColor"
      strokeWidth="1.3"
      fill="none"
    />
  </svg>
);
