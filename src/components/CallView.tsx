import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Message } from "../api";
import {
  speakText,
  startListening,
  STT_LANGUAGES,
  stopSpeech,
  selectedOption,
  selectedId,
  selectModel,
  TTS_MODELS,
  type ListenHandle,
  type TtsMode,
} from "../speech";
import { OVERLAY_TEMPLATES, Tracker, type Landmark, type TrackFrame } from "../tracking";
import { MessageBody, sanitizeSvg } from "./UiBlocks";
import { SpeechModels } from "./SpeechModels";
import type { LiveItem } from "./ChatView";

interface Props {
  conversationId: string;
  live: LiveItem[];
  messages: Message[];
  running: boolean;
  onSend: (text: string, images: string[], audio: string[]) => void;
  onClose: () => void;
}

const OVERLAY_KEY = "sabaguy.overlayCode";

interface Caption {
  role: "user" | "ai";
  text: string;
  /// The word currently being spoken, if any.
  word?: string;
}

/// Most recent fenced block in one of the given languages.
function lastFence(text: string, languages: string[]): string | null {
  const re = /```([a-zA-Z0-9+#._-]*)[ \t]*\r?\n([\s\S]*?)```/g;
  let found: string | null = null;
  for (const match of text.matchAll(re)) {
    if (languages.includes((match[1] || "").toLowerCase())) found = match[2];
  }
  return found;
}

/// The model's canvas: interactive HTML, animated SVG, or the rendered message.
function CanvasView({ text, onPrompt }: { text: string; onPrompt: (t: string) => void }) {
  const html = lastFence(text, ["html"]);
  const svg = lastFence(text, ["svg"]);
  if (html) {
    return (
      <iframe
        className="canvas-frame"
        sandbox="allow-scripts allow-forms allow-modals allow-popups"
        srcDoc={html}
        title="canvas"
      />
    );
  }
  if (svg) {
    return <div className="canvas-svg" dangerouslySetInnerHTML={{ __html: sanitizeSvg(svg) }} />;
  }
  return (
    <div className="canvas-text">
      {text ? (
        <MessageBody text={text} onPrompt={onPrompt} />
      ) : (
        <div className="canvas-placeholder">
          <div className="serif" style={{ fontSize: 22, marginBottom: 8 }}>
            The canvas is quiet.
          </div>
          <div className="faint">
            Ask for a game, a chart, an animation, a page, or a file from your computer and it
            renders here.
          </div>
        </div>
      )}
    </div>
  );
}

/// The camera view is mirrored for selfie use; landmarks come from the raw
/// feed, so flip x to keep overlays aligned with what the user sees.
function flipX(frame: TrackFrame): TrackFrame {
  const flip = (p: Landmark): Landmark => ({ ...p, x: 1 - p.x });
  return {
    ...frame,
    face: frame.face?.map(flip) ?? null,
    hands: frame.hands.map((h) => ({ ...h, landmarks: h.landmarks.map(flip) })),
    pose: frame.pose?.map(flip) ?? null,
  };
}

export function CallView({ conversationId, live, messages, running, onSend, onClose }: Props) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const overlayRef = useRef<HTMLIFrameElement>(null);
  const trackerRef = useRef<Tracker | null>(null);
  const rafRef = useRef<number>(0);
  const lastPostedRef = useRef<number>(0);
  const captionTimer = useRef<number | undefined>(undefined);
  const spokenRef = useRef(0);
  const listenRef = useRef<ListenHandle | null>(null);
  const wordTimerRef = useRef<number | undefined>(undefined);

  const [cameraOn, setCameraOn] = useState(false);
  const [cameraError, setCameraError] = useState<string | null>(null);
  const [videoSize, setVideoSize] = useState({ w: 0, h: 0 });
  const [stageSize, setStageSize] = useState({ w: 0, h: 0 });
  const [ttsOn, setTtsOn] = useState(true);
  const [micOn, setMicOn] = useState(false);
  const micOnRef = useRef(false);
  const [caption, setCaption] = useState<Caption | null>(null);
  const [text, setText] = useState("");
  const [transcriptOpen, setTranscriptOpen] = useState(false);
  const [trackFace, setTrackFace] = useState(true);
  const [trackHands, setTrackHands] = useState(true);
  const [trackPose, setTrackPose] = useState(false);
  const [trackingReady, setTrackingReady] = useState(false);
  const [trackingError, setTrackingError] = useState<string | null>(null);
  const [overlay, setOverlay] = useState<string>(
    () => localStorage.getItem(OVERLAY_KEY) ?? OVERLAY_TEMPLATES[0].code
  );
  const [overlayEditing, setOverlayEditing] = useState(false);
  const [modelsOpen, setModelsOpen] = useState(false);
  const [overlayFiles, setOverlayFiles] = useState<string[]>([]);
  const [ttsModel, setTtsModel] = useState(() => selectedId("tts"));
  const [speaker, setSpeaker] = useState(
    () => localStorage.getItem(`sabaguy.ttsSpeaker.${selectedId("tts")}`) ?? "0"
  );

  useEffect(() => {
    setSpeaker(localStorage.getItem(`sabaguy.ttsSpeaker.${ttsModel}`) ?? "0");
  }, [ttsModel]);
  const [ttsMode, setTtsMode] = useState<TtsMode>(
    () => (localStorage.getItem("sabaguy.ttsMode") as TtsMode) ?? "phrases"
  );
  const [language, setLanguage] = useState(
    () => localStorage.getItem("sabaguy.callLanguage") ?? "en"
  );

  useEffect(() => {
    localStorage.setItem("sabaguy.ttsMode", ttsMode);
  }, [ttsMode]);

  useEffect(() => {
    localStorage.setItem("sabaguy.callLanguage", language);
  }, [language]);
  const [notice, setNotice] = useState<string | null>(null);

  const showCaption = useCallback((next: Caption, holdMs = 4500) => {
    setCaption(next);
    window.clearTimeout(captionTimer.current);
    captionTimer.current = window.setTimeout(() => setCaption(null), holdMs);
  }, []);

  const frameCapture = useCallback((): string | null => {
    const video = videoRef.current;
    if (!video || video.videoWidth === 0) return null;
    const canvas = document.createElement("canvas");
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    canvas.getContext("2d")?.drawImage(video, 0, 0);
    return canvas.toDataURL("image/jpeg", 0.8);
  }, []);

  // Camera lifecycle.
  useEffect(() => {
    if (!cameraOn) return;
    let stream: MediaStream | null = null;
    navigator.mediaDevices
      .getUserMedia({ video: true, audio: false })
      .then((s) => {
        stream = s;
        if (videoRef.current) {
          videoRef.current.srcObject = s;
          videoRef.current.play().catch(() => {});
        }
      })
      .catch((e) => setCameraError(String(e)));
    return () => {
      stream?.getTracks().forEach((t) => t.stop());
    };
  }, [cameraOn]);

  // Track the stage size so the camera fits its native aspect ratio.
  useEffect(() => {
    const el = stageRef.current;
    if (!el || !cameraOn) return;
    const observer = new ResizeObserver(([entry]) =>
      setStageSize({ w: entry.contentRect.width, h: entry.contentRect.height })
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [cameraOn]);

  // Tracker lifecycle.
  useEffect(() => {
    if (!cameraOn) return;
    const tracker = new Tracker();
    trackerRef.current = tracker;
    setTrackingReady(false);
    tracker
      .init({ face: trackFace, hands: trackHands, pose: trackPose })
      .then(() => setTrackingReady(true))
      .catch((e) => setTrackingError(String(e)));
    return () => {
      tracker.close();
      trackerRef.current = null;
    };
  }, [cameraOn, trackFace, trackHands, trackPose]);

  // Feed landmark frames to the overlay ~15 times per second.
  useEffect(() => {
    const loop = () => {
      rafRef.current = requestAnimationFrame(loop);
      const video = videoRef.current;
      const tracker = trackerRef.current;
      const frameDoc = overlayRef.current?.contentWindow;
      if (!video || !tracker || !frameDoc || !trackingReady) return;
      const now = performance.now();
      if (now - lastPostedRef.current < 66) return;
      lastPostedRef.current = now;
      try {
        const frame = tracker.detect(video, now);
        if (frame) frameDoc.postMessage(flipX(frame), "*");
      } catch {
        /* model not ready yet */
      }
    };
    rafRef.current = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(rafRef.current);
  }, [trackingReady]);

  // Speak only when the reply is finished (no realtime TTS), as one job.
  useEffect(() => {
    if (!ttsOn || running) return;
    const last = [...messages].reverse().find((m) => m.role === "assistant");
    if (!last || last.id <= spokenRef.current || !last.content.trim()) return;
    spokenRef.current = last.id;
    void speakText(last.content, ttsModel, ttsMode, {
      onSegment: (segment) => {
        showCaption({ role: "ai", text: segment }, 20_000);
        window.clearInterval(wordTimerRef.current);
        const words = segment.split(/\s+/).filter(Boolean);
        let index = 0;
        wordTimerRef.current = window.setInterval(() => {
          if (index >= words.length) {
            window.clearInterval(wordTimerRef.current);
            return;
          }
          setCaption({ role: "ai", text: segment, word: words[index] });
          index += 1;
        }, 260);
      },
      onError: (message) => setNotice(`Voice: ${message}`),
    });
  }, [messages, running, ttsOn, ttsModel, ttsMode, showCaption]);

  // Overlays the agent wrote are files in the thread workspace.
  useEffect(() => {
    if (!overlayEditing || !conversationId) return;
    let cancelled = false;
    (async () => {
      try {
        const root = await api.threadWorkspace(conversationId);
        const entries = await api.filesList(`${root}\\overlays`);
        if (!cancelled) {
          setOverlayFiles(entries.filter((e) => !e.isDir).map((e) => e.path));
        }
      } catch {
        if (!cancelled) setOverlayFiles([]);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [overlayEditing, conversationId]);

  useEffect(() => {
    // Show the model manager when the selected engines are not installed yet.
    api
      .modelsList("")
      .then((files) => {
        const have = new Set(files.map((f) => f.path));
        const missing = [...selectedOption("stt").files, ...selectedOption("tts").files].some(
          (f) => !have.has(f.path)
        );
        if (missing) setModelsOpen(true);
      })
      .catch(() => {});
    // Warm the voice model while the call UI opens instead of on first reply.
    return () => {
      stopSpeech();
      window.clearTimeout(captionTimer.current);
    };
  }, []);

  const sendText = (value: string) => {
    const trimmed = value.trim();
    if (!trimmed) return;
    const frame = cameraOn ? frameCapture() : null;
    showCaption({ role: "user", text: trimmed.slice(0, 160) });
    onSend(trimmed, frame ? [frame] : [], []);
    setText("");
  };

  // Mic toggle: stays open across rounds. Each utterance is sent after a
  // short silence and listening restarts, like a natural conversation.
  const listenOnce = async () => {
    if (!micOnRef.current) return;
    try {
      stopSpeech();
      setNotice(null);
      showCaption({ role: "user", text: "listening…" }, 60_000);
      const handle = await startListening({
        language,
        onPartial: (t) => showCaption({ role: "user", text: t }, 60_000),
        onStatus: (t) => setNotice(t),
        onSilence: (finalText) => {
          listenRef.current = null;
          if (finalText.trim()) {
            sendText(finalText);
          } else {
            setCaption(null);
          }
          // Natural rounds: keep the mic open unless the user turned it off.
          if (micOnRef.current) {
            window.setTimeout(() => void listenOnce(), 300);
          }
        },
      });
      listenRef.current = handle;
    } catch (e) {
      micOnRef.current = false;
      setMicOn(false);
      setCaption(null);
      setNotice(`Speech recognition unavailable: ${e}`);
    }
  };

  const toggleMic = () => {
    if (micOnRef.current) {
      micOnRef.current = false;
      setMicOn(false);
      const handle = listenRef.current;
      listenRef.current = null;
      void handle?.stop();
    } else {
      micOnRef.current = true;
      setMicOn(true);
      void listenOnce();
    }
  };
  const liveText = [...live].reverse().find((item) => item.type === "text");
  const lastAssistant = [...messages].reverse().find((m) => m.role === "assistant");
  const canvasText = liveText?.text ?? lastAssistant?.content ?? "";

  const scale =
    videoSize.w > 0 && stageSize.w > 0
      ? Math.min(stageSize.w / videoSize.w, stageSize.h / videoSize.h)
      : 1;
  const fitW = Math.round(videoSize.w * scale);
  const fitH = Math.round(videoSize.h * scale);

  return (
    <div className="call-full">
      <div className="call-top">
        <span className="mono" style={{ letterSpacing: "0.12em" }}>
          CALL · {running ? "agent working" : "agent ready"}
        </span>
        <span style={{ flex: 1 }} />
        {cameraOn && (
          <span className="mono faint" style={{ fontSize: 10 }}>
            {trackingReady ? "tracking" : "tracking…"}
          </span>
        )}
        <button className="ghost" onClick={() => setModelsOpen((v) => !v)}>
          models
        </button>
        <button className="ghost" onClick={() => setTranscriptOpen((v) => !v)}>
          thread
        </button>
        <button className="ghost" onClick={() => setTtsOn((v) => !v)}>
          voice {ttsOn ? "on" : "off"}
        </button>
        <button className="ghost" onClick={() => setOverlayEditing((v) => !v)}>
          overlay
        </button>
      </div>

      <div className="call-main">
        <div className="call-canvas-area">
          <div className="call-stage" ref={stageRef}>
            {cameraOn ? (
              <div
                className="camera-inner"
                style={fitW > 0 ? { width: fitW, height: fitH } : { width: "100%", height: "100%" }}
              >
                <video
                  ref={videoRef}
                  muted
                  playsInline
                  className="canvas-video"
                  onLoadedMetadata={(e) => {
                    const v = e.currentTarget;
                    if (v.videoWidth && v.videoHeight) {
                      setVideoSize({ w: v.videoWidth, h: v.videoHeight });
                    }
                  }}
                />
                <iframe
                  ref={overlayRef}
                  className="canvas-overlay"
                  sandbox="allow-scripts"
                  srcDoc={overlay}
                  title="overlay"
                />
              </div>
            ) : (
              <CanvasView text={canvasText} onPrompt={(t) => sendText(t)} />
            )}
          </div>

          {caption && (
            <div className={`caption-overlay ${caption.role}`}>
              <span className="caption-who">{caption.role === "user" ? "you" : "sabaguy"}</span>
              {caption.word ? (
                (() => {
                  const index = caption.text.indexOf(caption.word);
                  if (index < 0) return caption.text;
                  return (
                    <>
                      {caption.text.slice(0, index)}
                      <mark>{caption.word}</mark>
                      {caption.text.slice(index + caption.word.length)}
                    </>
                  );
                })()
              ) : (
                caption.text
              )}
            </div>
          )}

          {modelsOpen && (
            <div className="overlay-editor" style={{ width: "min(720px, 94%)" }}>
              <div className="panel-title">
                <span>Speech models</span>
                <button className="ghost" onClick={() => setModelsOpen(false)}>
                  close
                </button>
              </div>
              <SpeechModels />
            </div>
          )}

          {overlayEditing && (
            <div className="overlay-editor">
              <div className="panel-title">
                <span>Overlay program</span>
                <button className="ghost" onClick={() => setOverlayEditing(false)}>
                  close
                </button>
              </div>
              <div style={{ display: "flex", gap: 4, flexWrap: "wrap", marginBottom: 8 }}>
                {OVERLAY_TEMPLATES.map((t) => (
                  <button key={t.name} onClick={() => setOverlay(t.code)}>
                    {t.name}
                  </button>
                ))}
              </div>
              {overlayFiles.length > 0 && (
                <div style={{ display: "flex", gap: 4, flexWrap: "wrap", marginBottom: 8 }}>
                  {overlayFiles.map((path) => (
                    <button
                      key={path}
                      className="chip"
                      style={{ cursor: "pointer" }}
                      onClick={async () => {
                        try {
                          setOverlay(await api.filesRead(path));
                        } catch {
                          /* unreadable file */
                        }
                      }}
                      title={path}
                    >
                      {path.split("\\").pop()}
                    </button>
                  ))}
                </div>
              )}
              <div style={{ display: "flex", gap: 12, marginBottom: 8 }}>
                <label className="toggle">
                  <input type="checkbox" checked={trackFace} onChange={(e) => setTrackFace(e.target.checked)} /> face
                </label>
                <label className="toggle">
                  <input type="checkbox" checked={trackHands} onChange={(e) => setTrackHands(e.target.checked)} /> hands
                </label>
                <label className="toggle">
                  <input type="checkbox" checked={trackPose} onChange={(e) => setTrackPose(e.target.checked)} /> pose
                </label>
              </div>
              <textarea
                className="mono"
                style={{ minHeight: 160, fontSize: 11 }}
                value={overlay}
                onChange={(e) => setOverlay(e.target.value)}
                spellCheck={false}
              />
              <div style={{ display: "flex", gap: 8, marginTop: 6 }}>
                <button
                  className="primary"
                  onClick={() => {
                    localStorage.setItem(OVERLAY_KEY, overlay);
                    setOverlayEditing(false);
                  }}
                >
                  Apply & remember
                </button>
              </div>
              <div className="field-help" style={{ marginTop: 6 }}>
                Receives frames with addEventListener("message", e =&gt; …): face, hands, pose,
                faceBlendshapes.
              </div>
            </div>
          )}
        </div>

        {transcriptOpen && (
          <aside className="call-transcript">
            <div className="panel-title">
              <span>Thread</span>
              <span className="mono faint">{messages.length}</span>
            </div>
            <div className="call-transcript-list">
              {messages.length === 0 && (
                <div className="faint" style={{ fontSize: 12 }}>
                  Nothing yet.
                </div>
              )}
              {messages.map((m) => (
                <div key={m.id} className={`transcript-msg ${m.role}`}>
                  <div className="caption-who">{m.role}</div>
                  <div style={{ whiteSpace: "pre-wrap" }}>
                    {m.content.length > 1200 ? `${m.content.slice(0, 1200)}…` : m.content}
                  </div>
                </div>
              ))}
            </div>
          </aside>
        )}
      </div>

      <div className="call-bottom">
        {notice && <div className="notice">{notice}</div>}
        {cameraError && <div className="notice error">camera: {cameraError}</div>}
        {trackingError && <div className="notice error">tracking: {trackingError}</div>}

        <div className="call-controls-row">
          <button
            className={`icon-button ${cameraOn ? "active" : ""}`}
            onClick={() => setCameraOn((v) => !v)}
            title={cameraOn ? "Turn camera off" : "Turn camera on"}
          >
            <CameraIcon />
          </button>
          <button
            className={`icon-button ${micOn ? "danger" : ""}`}
            onClick={toggleMic}
            title={micOn ? "Stop listening" : "Start listening (sends after you pause)"}
          >
            <MicIcon />
          </button>
          <input
            className="call-input"
            placeholder="Type a message… (Enter to send)"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                if ((e.nativeEvent as KeyboardEvent).isComposing) return;
                e.preventDefault();
                sendText(text);
              }
            }}
          />
          <button className="icon-button primary" onClick={() => sendText(text)} title="Send">
            <SendIcon />
          </button>
          <select
            className="cat-select"
            value={ttsModel}
            onChange={(e) => {
              setTtsModel(e.target.value);
              selectModel("tts", e.target.value);
            }}
            title="Voice model (runs natively in the app)"
          >
            {TTS_MODELS.map((m) => (
              <option key={m.id} value={m.id}>
                {m.languages} · {m.label}
              </option>
            ))}
          </select>
          <input
            type="number"
            min={0}
            className="cat-select"
            style={{ width: 62 }}
            value={speaker}
            onChange={(e) => {
              setSpeaker(e.target.value);
              localStorage.setItem(`sabaguy.ttsSpeaker.${ttsModel}`, e.target.value);
            }}
            title="Voice number for this model"
          />
          <select
            className="cat-select"
            value={ttsMode}
            onChange={(e) => setTtsMode(e.target.value as TtsMode)}
            title="How replies are spoken"
          >
            <option value="finish">speak: whole reply</option>
            <option value="paragraphs">speak: by paragraph</option>
            <option value="phrases">speak: by phrase</option>
          </select>
          <select
            className="cat-select"
            value={language}
            onChange={(e) => setLanguage(e.target.value)}
            title="Speech recognition language"
          >
            {STT_LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.label}
              </option>
            ))}
          </select>
          <button className="danger" onClick={onClose}>
            End
          </button>
        </div>
      </div>
    </div>
  );
}

const CameraIcon = () => (
  <svg width="15" height="15" viewBox="0 0 16 16" aria-hidden="true">
    <rect x="1.5" y="4.5" width="9" height="7" stroke="currentColor" fill="none" strokeWidth="1.3" />
    <path d="M10.5 7 14.5 5v6l-4-2z" stroke="currentColor" fill="none" strokeWidth="1.3" />
  </svg>
);

const MicIcon = () => (
  <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
    <rect x="5.5" y="1.5" width="5" height="8" rx="2.5" stroke="currentColor" fill="none" strokeWidth="1.3" />
    <path d="M3.5 8a4.5 4.5 0 0 0 9 0M8 12.5V14.5" stroke="currentColor" fill="none" strokeWidth="1.3" />
  </svg>
);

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
