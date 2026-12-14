import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  type ConversationSummary,
  type HarnessEvent,
  type Message,
  type PermissionRequest,
  type PlanStepState,
  type ToolActivity,
} from "./api";
import { useHarnessEvents } from "./hooks";
import { ChatView, type LiveItem } from "./components/ChatView";
import { RightPanel } from "./components/RightPanel";
import { WebView } from "./components/WebView";
import { SkillsView } from "./components/SkillsView";
import { ToolsView } from "./components/ToolsView";
import { MemoryView } from "./components/MemoryView";
import { SettingsView } from "./components/SettingsView";
import { ArtifactsView } from "./components/ArtifactsView";
import { CallView } from "./components/CallView";
import { TasksView } from "./components/TasksView";
import { FilesView } from "./components/FilesView";
import { Onboarding } from "./components/Onboarding";
import { WhatsNew } from "./components/WhatsNew";

type View = "chat" | "artifacts" | "tasks" | "files" | "skills" | "web" | "tools" | "memory" | "settings";

const NAV: { id: View; label: string; glyph: string }[] = [
  { id: "chat", label: "Chat", glyph: "◒" },
  { id: "artifacts", label: "Artifacts", glyph: "◫" },
  { id: "tasks", label: "Tasks", glyph: "◷" },
  { id: "files", label: "Files", glyph: "▤" },
  { id: "skills", label: "Skills", glyph: "⌘" },
  { id: "web", label: "Web", glyph: "◍" },
  { id: "tools", label: "Tools", glyph: "⚙" },
  { id: "memory", label: "Memory", glyph: "☰" },
  { id: "settings", label: "Settings", glyph: "≡" },
];

export default function App() {
  const [view, setView] = useState<View>("chat");
  const [conversations, setConversations] = useState<ConversationSummary[]>([]);
  const [conversationId, setConversationId] = useState<string>("");
  const [messages, setMessages] = useState<Message[]>([]);
  const [live, setLive] = useState<LiveItem[]>([]);
  const [running, setRunning] = useState(false);
  const [steps, setSteps] = useState<PlanStepState[]>([]);
  const [toolActivity, setToolActivity] = useState<ToolActivity[]>([]);
  const [permissions, setPermissions] = useState<PermissionRequest[]>([]);
  const permission = permissions[0] ?? null;
  const [runState, setRunState] = useState<string | null>(null);
  const [model, setModel] = useState<string | null>(null);
  const [panelOpen, setPanelOpen] = useState(false);
  const [draftMessage, setDraftMessage] = useState("");
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameText, setRenameText] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteQuery, setPaletteQuery] = useState("");
  const [toast, setToast] = useState<string | null>(null);
  const [backgroundRunning, setBackgroundRunning] = useState(0);
  const [stats, setStats] = useState<{ tokensPerSec: number; model: string } | null>(null);
  const [terminalLine, setTerminalLine] = useState<string | null>(null);
  const [browserThumb, setBrowserThumb] = useState<string | null>(null);
  const [browserActive, setBrowserActive] = useState(false);
  const [paused, setPaused] = useState(false);
  const [headed, setHeaded] = useState(false);
  const [callOpen, setCallOpen] = useState(false);
  const activeRef = useRef<string>("");
  const tokenBufferRef = useRef("");
  const flushScheduledRef = useRef(false);

  activeRef.current = conversationId;

  const refreshConversations = useCallback(async () => {
    setConversations(await api.listConversations());
  }, []);

  const openConversation = useCallback(async (id: string) => {
    setConversationId(id);
    setLive([]);
    setSteps([]);
    setToolActivity([]);
    setRunState(null);
    setStats(null);
    setMessages(id ? await api.loadConversation(id) : []);
  }, []);

  useEffect(() => {
    refreshConversations();
  }, [refreshConversations]);

  useEffect(() => {
    if (!toast) return;
    const id = setTimeout(() => setToast(null), 6000);
    return () => clearTimeout(id);
  }, [toast]);

  const handleEvent = useCallback(
    (e: HarnessEvent) => {
      const flushTokens = () => {
        const buffered = tokenBufferRef.current;
        tokenBufferRef.current = "";
        if (!buffered) return;
        setLive((prev) => {
          const last = prev[prev.length - 1];
          if (last?.type === "text") {
            return [...prev.slice(0, -1), { type: "text", text: last.text + buffered }];
          }
          return [...prev, { type: "text", text: buffered }];
        });
      };

      // These matter no matter which thread is open.
      if (e.kind === "permission") {
        setPermissions((prev) => [...prev, e.data.request as PermissionRequest]);
        return;
      }
      if (e.kind === "memory") {
        const saved = (e.data.saved as string[] | undefined) ?? [];
        if (saved.length > 0) setToast(`Remembered: ${saved.join(" · ")}`);
        return;
      }
      if (e.kind === "scheduled") {
        const task = e.data.task as { title?: string } | undefined;
        setToast(`Scheduled task fired: ${task?.title ?? "task"}`);
        refreshConversations();
        return;
      }

      const conv = String(e.data.conversation ?? "");
      if (conv && conv !== activeRef.current) {
        // Background thread: surface progress without touching the open thread.
        if (e.kind === "run_state") {
          const state = String(e.data.state ?? "");
          if (state === "started") setBackgroundRunning((n) => n + 1);
          if (state === "finished" || state === "cancelled" || state === "error") {
            setBackgroundRunning((n) => Math.max(0, n - 1));
            setToast(
              state === "error"
                ? "A background thread hit an error"
                : "A background thread finished"
            );
            refreshConversations();
          }
        }
        if (e.kind === "error") setToast(`Background error: ${String(e.data.message ?? "")}`);
        return;
      }
      switch (e.kind) {
        case "token": {
          tokenBufferRef.current += String(e.data.delta ?? "");
          if (!flushScheduledRef.current) {
            flushScheduledRef.current = true;
            requestAnimationFrame(() => {
              flushScheduledRef.current = false;
              flushTokens();
            });
          }
          break;
        }
        case "run_state": {
          const state = String(e.data.state ?? "");
          setRunState(state === "started" ? "running" : state);
          if (state === "started") {
            setRunning(true);
            setLive([]);
            tokenBufferRef.current = "";
            setSteps([]);
            setToolActivity([]);
          }
          if (state === "finished" || state === "cancelled" || state === "error") {
            setRunning(false);
            const detail = e.data.detail as Record<string, unknown> | undefined;
            if (detail?.model) setModel(String(detail.model));
            if (detail?.tokensPerSec !== undefined) {
              setStats({
                tokensPerSec: Number(detail.tokensPerSec),
                model: String(detail.modelLabel ?? detail.model ?? ""),
              });
            }
            setTimeout(async () => {
              setMessages(await api.loadConversation(activeRef.current).catch(() => []));
              setLive([]);
              refreshConversations();
            }, 120);
          }
          break;
        }
        case "step":
          setSteps((prev) => {
            const index = Number(e.data.index ?? 0);
            const title = String(e.data.title ?? "");
            const status = String(e.data.status ?? "pending");
            const existing = prev.findIndex((s) => s.index === index);
            if (existing >= 0) {
              const next = [...prev];
              next[existing] = { index, title, status };
              return next;
            }
            return [...prev, { index, title, status }];
          });
          break;
        case "tool": {
          flushTokens();
          const name = String(e.data.name ?? "");
          if (name.startsWith("browser_")) setBrowserActive(true);
          const phase = String(e.data.phase ?? "");
          const detail = (e.data.detail as Record<string, unknown>) ?? {};
          setToolActivity((prev) => [...prev, { name, phase, detail, at: Date.now() }]);
          setLive((prev) => {
            if (phase === "start") {
              return [...prev, { type: "tool", name, phase, detail, at: Date.now() }];
            }
            const index = [...prev]
              .reverse()
              .findIndex((i) => i.type === "tool" && i.name === name && i.phase === "start");
            if (index < 0) return [...prev, { type: "tool", name, phase, detail, at: Date.now() }];
            const realIndex = prev.length - 1 - index;
            const next = [...prev];
            next[realIndex] = { type: "tool", name, phase, detail, at: Date.now() };
            return next;
          });
          break;
        }
        case "computer":
          setTerminalLine(String(e.data.line ?? ""));
          break;
        case "error":
          setRunning(false);
          break;
      }
    },
    [refreshConversations]
  );

  useHarnessEvents(handleEvent);

  useEffect(() => {
    if (!browserActive || !panelOpen) return;
    let cancelled = false;
    const tick = async () => {
      try {
        const thumb = await api.browserPeek();
        if (!cancelled) setBrowserThumb(thumb);
      } catch {
        /* browser not running */
      }
    };
    tick();
    const id = setInterval(tick, 7000);
    return () => {
      cancelled = true;
      clearInterval(id);
    };
  }, [browserActive, panelOpen]);

  useEffect(() => {
    api.browserHeaded().then(setHeaded).catch(() => {});
  }, []);

  const send = async (
    text: string,
    model: string | null,
    images: string[],
    audio: string[],
    thinking: string | null,
    forcePlan: boolean,
    call = false
  ) => {
    let conv = conversationId;
    if (!conv) {
      conv = await api.newConversation();
      setConversationId(conv);
    }
    const optimistic: Message = {
      id: Date.now(),
      conversationId: conv,
      role: "user",
      content: text || "(image)",
      toolCalls: null,
      toolCallId: null,
      createdAt: new Date().toISOString(),
      reactions: "",
    };
    setMessages((prev) => [...prev, optimistic]);
    setLive([]);
    setRunning(true);
    setRunState("running");
    try {
      await api.sendMessage({ conversation: conv, text, model, images, audio, thinking, forcePlan, call });
    } catch (e) {
      setRunning(false);
      setRunState("error");
      setMessages((prev) => [
        ...prev,
        {
          id: Date.now() + 1,
          conversationId: conv,
          role: "system",
          content: `Error: ${String(e)}`,
          toolCalls: null,
          toolCallId: null,
          createdAt: new Date().toISOString(),
          reactions: "",
        },
      ]);
    }
    refreshConversations();
  };

  const cancel = async () => {
    if (conversationId) await api.cancelTurn(conversationId);
  };

  const regenerate = async (model: string | null) => {
    if (!conversationId) return;
    setRunning(true);
    setRunState("running");
    await api.regenerate(conversationId, model);
  };

  const editMessage = async (message: Message, text: string) => {
    if (!conversationId) return;
    setRunning(true);
    setRunState("running");
    await api.editMessage(conversationId, message.id, text);
  };

  const react = async (message: Message, emoji: string) => {
    const current = message.reactions ? message.reactions.split(" ") : [];
    const next = current.includes(emoji)
      ? current.filter((e) => e !== emoji)
      : [...current, emoji];
    await api.setReaction(message.id, next.join(" "));
    setMessages((prev) =>
      prev.map((m) => (m.id === message.id ? { ...m, reactions: next.join(" ") } : m))
    );
  };

  const renameConversation = async (id: string, title: string) => {
    if (!title.trim()) return;
    await api.renameConversation(id, title.trim());
    await refreshConversations();
    setRenamingId(null);
  };

  const deleteConversation = async (id: string) => {
    await api.deleteConversation(id);
    if (id === conversationId) {
      setConversationId("");
      setMessages([]);
      setLive([]);
    }
    await refreshConversations();
  };

  const respondPermission = async (approved: boolean) => {
    const current = permissions[0];
    if (!current) return;
    await api.computerRespond(current.id, approved);
    setPermissions((prev) => prev.slice(1));
  };

  const abort = async () => {
    await api.computerAbort();
    const current = permissions[0];
    if (current) {
      await api.computerRespond(current.id, false);
      setPermissions((prev) => prev.slice(1));
    }
  };

  const newChat = async () => {
    const id = await api.newConversation();
    await openConversation(id);
    setView("chat");
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteQuery("");
        setPaletteOpen((v) => !v);
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
        e.preventDefault();
        newChat();
      }
      if ((e.ctrlKey || e.metaKey) && e.key === "\\") {
        e.preventDefault();
        setPanelOpen((v) => !v);
      }
      const digit = Number(e.key);
      if ((e.ctrlKey || e.metaKey) && digit >= 1 && digit <= NAV.length) {
        e.preventDefault();
        setView(NAV[digit - 1].id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const headerTitle = useMemo(() => {
    if (view === "chat") {
      const c = conversations.find((c) => c.id === conversationId);
      return c?.title ?? "New conversation";
    }
    return NAV.find((n) => n.id === view)?.label ?? view;
  }, [view, conversations, conversationId]);

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">sabaguy</div>
          <div className="brand-sub">personal agent · local-first</div>
        </div>
        <nav className="nav">
          {NAV.map((n, i) => (
            <button
              key={n.id}
              className={`nav-item ${view === n.id ? "active" : ""}`}
              onClick={() => setView(n.id)}
            >
              <span className="nav-glyph">{n.glyph}</span>
              {n.label}
              <span style={{ flex: 1 }} />
              <span className="mono faint" style={{ fontSize: 9.5 }}>
                ⌘{i + 1}
              </span>
            </button>
          ))}
        </nav>
        <div className="conv-list">
          <div className="conv-head">
            <span
              className="mono faint"
              style={{ fontSize: 10, textTransform: "uppercase", letterSpacing: "0.1em" }}
            >
              Threads
            </span>
            <button className="ghost" style={{ padding: "2px 7px" }} onClick={newChat} title="New (Ctrl+N)">
              +
            </button>
          </div>
          {conversations.map((c) => (
            <div
              key={c.id}
              className={`conv-row ${c.id === conversationId ? "active" : ""}`}
              onClick={() => {
                openConversation(c.id);
                setView("chat");
              }}
              title={`${c.title} · ${c.messageCount} messages`}
            >
              {renamingId === c.id ? (
                <input
                  autoFocus
                  value={renameText}
                  onClick={(e) => e.stopPropagation()}
                  onChange={(e) => setRenameText(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") renameConversation(c.id, renameText);
                    if (e.key === "Escape") setRenamingId(null);
                  }}
                  onBlur={() => renameConversation(c.id, renameText)}
                />
              ) : (
                <>
                  <span className="conv-name">{c.title}</span>
                  <span className="conv-actions">
                    <button
                      className="ghost"
                      title="Rename"
                      onClick={(e) => {
                        e.stopPropagation();
                        setRenamingId(c.id);
                        setRenameText(c.title);
                      }}
                    >
                      ✎
                    </button>
                    <button
                      className="ghost"
                      title={confirmDeleteId === c.id ? "Click again to delete" : "Delete"}
                      onClick={(e) => {
                        e.stopPropagation();
                        if (confirmDeleteId === c.id) {
                          deleteConversation(c.id);
                          setConfirmDeleteId(null);
                        } else {
                          setConfirmDeleteId(c.id);
                          setTimeout(
                            () => setConfirmDeleteId((v) => (v === c.id ? null : v)),
                            3000
                          );
                        }
                      }}
                    >
                      {confirmDeleteId === c.id ? "!" : "×"}
                    </button>
                  </span>
                </>
              )}
            </div>
          ))}
        </div>
        <div className="sidebar-foot">
          <span>ctrl+n new · ctrl+\ panel · v2.5.2</span>
        </div>
      </aside>

      <main className="main">
        <div className="main-head">
          <h1>{headerTitle}</h1>
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span className="head-meta">
              {running ? "working" : "ready"}
              {backgroundRunning > 0 ? ` · ${backgroundRunning} in background` : ""}
            </span>
            <button className="panel-toggle" onClick={() => setPanelOpen((v) => !v)}>
              {panelOpen ? "Hide panel" : "Show panel"}
            </button>
          </div>
        </div>
        <div
          className="content"
          style={
            view === "chat"
              ? { padding: "0 28px", display: "flex", flexDirection: "column" }
              : undefined
          }
        >
          {view === "chat" && (
            <ChatView
              conversationId={conversationId}
              messages={messages}
              live={live}
              running={running}
              stats={stats}
              draft={draftMessage}
              onDraftConsumed={() => setDraftMessage("")}
              onSend={send}
              onCancel={cancel}
              onCall={() => setCallOpen(true)}
              onRegenerate={regenerate}
              onEditMessage={editMessage}
              onReact={react}
            />
          )}
          {view === "artifacts" && <ArtifactsView currentConversation={conversationId} />}
          {view === "tasks" && <TasksView />}
          {view === "files" && <FilesView />}
          {view === "skills" && (
            <SkillsView
              onSendToChat={(text) => {
                setView("chat");
                setDraftMessage(text);
              }}
            />
          )}
          {view === "web" && <WebView />}
          {view === "tools" && <ToolsView />}
          {view === "memory" && <MemoryView />}
          {view === "settings" && <SettingsView />}
        </div>
      </main>

      <RightPanel
        open={panelOpen}
        steps={steps}
        tools={toolActivity}
        permission={permission}
          runState={runState}
          model={model}
          browserThumb={browserThumb}
          terminalLine={terminalLine}
          paused={paused}
          headed={headed}
          onTogglePause={async () => {
            const next = !paused;
            await api.setPaused(next);
            setPaused(next);
          }}
          onToggleHeaded={async () => {
            const next = !headed;
            await api.setBrowserHeaded(next);
            setHeaded(next);
          }}
          onRespond={respondPermission}
          onAbort={abort}
      />

      {callOpen && (
        <CallView
          conversationId={conversationId}
          live={live}
          messages={messages}
          running={running}
          onSend={(text, images, audio) =>
            send(text || "(voice message)", null, images, audio, null, false, true)
          }
          onClose={() => setCallOpen(false)}
        />
      )}

      {paletteOpen && (
        <div className="permission-backdrop" onClick={() => setPaletteOpen(false)}>
          <div className="palette" onClick={(e) => e.stopPropagation()}>
            <input
              autoFocus
              placeholder="Jump to a view or run an action…"
              value={paletteQuery}
              onChange={(e) => setPaletteQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setPaletteOpen(false);
              }}
            />
            {NAV.filter((n) => n.label.toLowerCase().includes(paletteQuery.toLowerCase())).map(
              (n) => (
                <button
                  key={n.id}
                  className="palette-item"
                  onClick={() => {
                    setView(n.id);
                    setPaletteOpen(false);
                  }}
                >
                  <span className="mono faint">{n.glyph}</span> {n.label}
                </button>
              )
            )}
            {"new chat".includes(paletteQuery.toLowerCase()) && (
              <button
                className="palette-item"
                onClick={() => {
                  newChat();
                  setPaletteOpen(false);
                }}
              >
                <span className="mono faint">+</span> New chat
              </button>
            )}
          </div>
        </div>
      )}

      {toast && <div className="toast">{toast}</div>}
      <Onboarding />
      <WhatsNew />
    </div>
  );
}
