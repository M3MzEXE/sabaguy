import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type ModelFile } from "../api";
import {
  catalog,
  selectModel,
  selectedId,
  setTtsProvider,
  ttsProvider,
  type SpeechModelOption,
} from "../speech";

interface Props {
  onSelectionChange?: () => void;
}

/// Install, select and delete speech models. Shown when a call opens and in
/// Settings -> Speech.
export function SpeechModels({ onSelectionChange }: Props) {
  const [files, setFiles] = useState<ModelFile[]>([]);
  const [stt, setStt] = useState(selectedId("stt"));
  const [tts, setTts] = useState(selectedId("tts"));
  const [providers, setProviders] = useState<Record<string, string>>({});
  const [progress, setProgress] = useState<Record<string, number>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [engineInfo, setEngineInfo] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setFiles(await api.modelsList(""));
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<{ path: string; received: number; total: number }>("model_progress", (event) => {
      const { path, received, total } = event.payload;
      setProgress((prev) => ({ ...prev, [path]: total > 0 ? received / total : 0 }));
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, []);

  const stored = (path: string) => files.some((f) => f.path === path);
  const installed = (option: SpeechModelOption) => {
    if (option.archiveDir) {
      // Extracted models: at least one file inside the model folder.
      return files.some((f) => f.path.startsWith(`${option.archiveDir}/`));
    }
    return option.files.every((f) => stored(f.path));
  };

  const download = async (option: SpeechModelOption) => {
    setBusy(option.id);
    setError(null);
    try {
      for (const file of option.files) {
        if (stored(file.path)) continue;
        await api.modelDownload(file.path, file.url, file.bundled);
        if (file.path.endsWith(".tar.bz2")) {
          await api.modelExtract(file.path, option.archiveDir ?? "");
        }
      }
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const remove = async (option: SpeechModelOption) => {
    setBusy(option.id);
    try {
      const prefix = option.archiveDir ?? option.files[0].path.split("/").slice(0, -1).join("/");
      for (const file of files) {
        if (file.path === prefix || file.path.startsWith(`${prefix}/`)) {
          try {
            await api.modelDelete(file.path);
          } catch {
            /* may be shared with another model */
          }
        }
      }
      await refresh();
    } finally {
      setBusy(null);
    }
  };

  const choose = (kind: "stt" | "tts", id: string) => {
    selectModel(kind, id);
    if (kind === "stt") setStt(id);
    else setTts(id);
    onSelectionChange?.();
  };

  const load = async (option: SpeechModelOption) => {
    const provider = providers[option.id] ?? ttsProvider(option.id);
    setBusy(option.id);
    setError(null);
    try {
      const info = await api.ttsInfo(option.id, provider);
      setEngineInfo(
        `${option.label}: ${info.sampleRate} Hz · ${info.numSpeakers} voice(s) · ${info.provider}`
      );
      setProviders((prev) => ({ ...prev, [option.id]: info.provider }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const groups = [
    { kind: "stt" as const, title: "Speech recognition", options: catalog("stt"), selected: stt },
    { kind: "tts" as const, title: "Voice", options: catalog("tts"), selected: tts },
  ];

  return (
    <div>
      {error && <div className="notice error">{error}</div>}
      {engineInfo && <div className="notice ok">{engineInfo}</div>}
      {groups.map((group) => (
        <div key={group.kind} className="settings-group" style={{ maxWidth: 820 }}>
          <div className="settings-group-head">
            <h2>{group.title}</h2>
            <span className="mono faint" style={{ fontSize: 10 }}>
              {group.kind === "stt"
                ? "realtime · light · balanced · quality"
                : "native inference · piper voices"}
            </span>
          </div>
          <div className="settings-group-body">
            <div className="model-catalog">
              {group.options.map((option) => {
                const ready = installed(option);
                const selected = group.selected === option.id;
                const done = option.files.filter((f) => stored(f.path)).length;
                const overall = option.files.length
                  ? option.files.reduce(
                      (sum, f) => sum + (progress[f.path] ?? (stored(f.path) ? 1 : 0)),
                      0
                    ) / option.files.length
                  : 0;
                const provider = providers[option.id] ?? ttsProvider(option.id);
                return (
                  <div key={option.id} className={`model-card ${selected ? "selected" : ""}`}>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                        <strong>{option.label}</strong>
                        <span
                          className={`chip ${
                            option.mode === "realtime"
                              ? "accent"
                              : option.mode === "quality"
                                ? "sage"
                                : ""
                          }`}
                        >
                          {option.mode}
                        </span>
                        <span className="chip">{option.languages}</span>
                        {selected && <span className="chip accent">in use</span>}
                      </div>
                      <div className="faint" style={{ fontSize: 12, marginTop: 3 }}>
                        {option.description}
                      </div>
                      {!ready && (
                        <div className="mono faint" style={{ fontSize: 10, marginTop: 4 }}>
                          {done}/{option.files.length} files
                          {option.sizeMB ? ` · ~${option.sizeMB} MB` : ""}
                        </div>
                      )}
                      {busy === option.id && !ready && (
                        <div className="timer-track" style={{ marginTop: 8 }}>
                          <div
                            className="timer-fill"
                            style={{ width: `${Math.round(overall * 100)}%` }}
                          />
                        </div>
                      )}
                    </div>
                    <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                      {group.kind === "tts" && ready && (
                        <>
                          <select
                            value={provider}
                            onChange={(e) => {
                              setTtsProvider(option.id, e.target.value);
                              setProviders((prev) => ({ ...prev, [option.id]: e.target.value }));
                            }}
                            style={{ width: "auto", fontSize: 11 }}
                            title="Inference device for this model"
                          >
                            <option value="cpu">CPU</option>
                            <option value="directml">GPU (DirectML)</option>
                          </select>
                          <button onClick={() => load(option)} disabled={busy === option.id}>
                            Load
                          </button>
                        </>
                      )}
                      {group.kind === "stt" && ready && (
                        <span className="chip" title="ruNNtime runs on WebGPU">
                          GPU
                        </span>
                      )}
                      {ready ? (
                        <>
                          <button onClick={() => choose(group.kind, option.id)} disabled={selected}>
                            Use
                          </button>
                          <button
                            className="danger"
                            onClick={() => remove(option)}
                            disabled={busy === option.id}
                          >
                            Delete
                          </button>
                        </>
                      ) : (
                        <button
                          className="primary"
                          onClick={() => download(option)}
                          disabled={busy !== null}
                        >
                          Download
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      ))}
      <div className="field-help" style={{ maxWidth: 820 }}>
        Speech runs natively in the app (sherpa-onnx for the voice, ruNNtime/WebGPU for
        recognition), so the UI never stalls. Models are stored in the app data folder and can be
        swapped or deleted at any time.
      </div>
    </div>
  );
}
