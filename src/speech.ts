// Speech engines.
//
// STT: ruNNtime zoo (Whisper multilingual / Moonshine) with models served from
//      the on-disk model store.
// TTS: sherpa-onnx native runtime (Piper/VITS voices) running in the Rust
//      backend with multi-threaded inference - no WASM, no UI stalls. Voice
//      models are downloaded into the model store and managed in-app.

import { invoke } from "@tauri-apps/api/core";
import { initRunntime } from "runntime/core";
import { createSpeechToText } from "runntime/zoo";
import { stripMarkdown } from "./audio";

export const MODEL_ORIGIN = "http://model.localhost";

export function modelUrl(path: string): string {
  return `${MODEL_ORIGIN}/${path}`;
}

export interface SpeechFile {
  /// Where the file lives in the model store.
  path: string;
  /// Remote source.
  url?: string;
  /// Copy embedded in the app binary (asset key under the frontend dist).
  bundled?: string;
}

export interface SpeechModelOption {
  id: string;
  label: string;
  kind: "stt" | "tts";
  mode: "realtime" | "light" | "balanced" | "quality";
  languages: string;
  description: string;
  arch?: "whisper" | "moonshine" | "moonshine-streaming";
  files: SpeechFile[];
  /// This entry is a .tar.bz2 archive extracted into `archiveDir`.
  archiveDir?: string;
  /// Known approximate size in MB (actual sizes come from the store).
  sizeMB?: number;
}

const WHISPER = "https://huggingface.co/software-mansion/runntime-whisper/resolve/main";
const MOONSHINE = "https://huggingface.co/software-mansion/runntime-moonshine/resolve/main";
const MOONSHINE_LIVE = "https://huggingface.co/software-mansion/runntime-moonshine-streaming/resolve/main";
const SHERPA_TTS = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models";

export const STT_MODELS: SpeechModelOption[] = [
  {
    id: "whisper-tiny",
    label: "Whisper Tiny",
    kind: "stt",
    mode: "light",
    languages: "Multilingual",
    description: "Fastest multilingual transcription. Good for quick notes.",
    arch: "whisper",
    sizeMB: 40,
    files: [
      { path: "whisper-tiny/model.safetensors", url: `${WHISPER}/tiny/int8/model.safetensors` },
      { path: "whisper-tiny/tokenizer.json", url: `${WHISPER}/tokenizer.json` },
    ],
  },
  {
    id: "whisper-base",
    label: "Whisper Base",
    kind: "stt",
    mode: "balanced",
    languages: "Multilingual",
    description: "Balanced accuracy and speed for everyday speech.",
    arch: "whisper",
    sizeMB: 101,
    files: [
      { path: "whisper-base/model.safetensors", url: `${WHISPER}/base/int8/model.safetensors` },
      { path: "whisper-base/tokenizer.json", url: `${WHISPER}/tokenizer.json` },
    ],
  },
  {
    id: "whisper-small",
    label: "Whisper Small",
    kind: "stt",
    mode: "quality",
    languages: "Multilingual",
    description: "Most accurate multilingual option. Needs more memory and time.",
    arch: "whisper",
    sizeMB: 250,
    files: [
      { path: "whisper-small/model.safetensors", url: `${WHISPER}/small/int8/model.safetensors` },
      { path: "whisper-small/tokenizer.json", url: `${WHISPER}/tokenizer.json` },
    ],
  },
  {
    id: "moonshine-base",
    label: "Moonshine Base",
    kind: "stt",
    mode: "light",
    languages: "English only",
    description: "Small English model with low latency.",
    arch: "moonshine",
    files: [
      { path: "moonshine-base/model.safetensors", url: `${MOONSHINE}/base/f16/model.safetensors` },
      { path: "moonshine-base/tokenizer.json", url: `${MOONSHINE}/tokenizer.json` },
    ],
  },
  {
    id: "moonshine-live",
    label: "Moonshine Live",
    kind: "stt",
    mode: "realtime",
    languages: "English only",
    description: "Streaming ASR tuned for live captions as you speak.",
    arch: "moonshine-streaming",
    files: [
      {
        path: "moonshine-live/model.safetensors",
        url: `${MOONSHINE_LIVE}/tiny/f16/model.safetensors`,
      },
      { path: "moonshine-live/tokenizer.json", url: `${MOONSHINE_LIVE}/tokenizer.json` },
    ],
  },
];

/// Native voice models (sherpa-onnx). Archives are extracted into the model
/// store by the speech model manager.
export const TTS_MODELS: SpeechModelOption[] = [
  {
    id: "kokoro-multi-fp32",
    label: "Kokoro · Multilingual",
    kind: "tts",
    mode: "balanced",
    languages: "8 languages",
    description:
      "Full-precision Kokoro with 103 voices (English, Spanish, French, Hindi, Italian, Japanese, Portuguese, Chinese). Fast on CPU.",
    files: [
      {
        path: "tts/kokoro-multi-fp32/kokoro-multi-lang-v1_1.tar.bz2",
        url: `${SHERPA_TTS}/kokoro-multi-lang-v1_1.tar.bz2`,
      },
    ],
    archiveDir: "tts/kokoro-multi-fp32",
    sizeMB: 348,
  },
  {
    id: "vits-ljs",
    label: "VITS · LJSpeech",
    kind: "tts",
    mode: "quality",
    languages: "English",
    description:
      "A different neural voice family (VITS, LJSpeech). Very fast on CPU, single voice.",
    files: [{ path: "tts/vits-ljs/vits-ljs.tar.bz2", url: `${SHERPA_TTS}/vits-ljs.tar.bz2` }],
    archiveDir: "tts/vits-ljs",
    sizeMB: 104,
  },  {
    id: "kokoro-en-int8",
    label: "Kokoro · English (int8)",
    kind: "tts",
    mode: "light",
    languages: "English",
    description:
      "Smaller download with 11 English voices. Quantized models can be slower on CPUs without int8 acceleration.",
    files: [
      {
        path: "tts/kokoro-en-int8/kokoro-int8-en-v0_19.tar.bz2",
        url: `${SHERPA_TTS}/kokoro-int8-en-v0_19.tar.bz2`,
      },
      { path: "tts/kokoro-en-int8/lexicon-us-en.txt", bundled: "tts/lexicon-us-en.txt" },
    ],
    archiveDir: "tts/kokoro-en-int8",
    sizeMB: 98,
  },
];
export function catalog(kind: "stt" | "tts"): SpeechModelOption[] {
  return kind === "stt" ? STT_MODELS : TTS_MODELS;
}

export function selectedId(kind: "stt" | "tts"): string {
  const stored = localStorage.getItem(`sabaguy.${kind}Model`);
  const list = catalog(kind);
  if (stored && list.some((m) => m.id === stored)) return stored;
  return kind === "stt" ? "whisper-base" : "kokoro-multi-fp32";
}

export function selectedOption(kind: "stt" | "tts"): SpeechModelOption {
  const id = selectedId(kind);
  return catalog(kind).find((m) => m.id === id) ?? catalog(kind)[0];
}

export function selectModel(kind: "stt" | "tts", id: string): void {
  localStorage.setItem(`sabaguy.${kind}Model`, id);
  if (kind === "stt") sttPromise = null;
}

export function ttsProvider(modelId: string): string {
  return localStorage.getItem(`sabaguy.ttsProvider.${modelId}`) ?? "cpu";
}

export function setTtsProvider(modelId: string, provider: string): void {
  localStorage.setItem(`sabaguy.ttsProvider.${modelId}`, provider);
}

export const STT_LANGUAGES: { code: string; label: string }[] = [
  { code: "en", label: "English" },
  { code: "pt", label: "Portuguese" },
  { code: "fr", label: "French" },
  { code: "es", label: "Spanish" },
  { code: "de", label: "German" },
  { code: "it", label: "Italian" },
  { code: "nl", label: "Dutch" },
  { code: "pl", label: "Polish" },
  { code: "ru", label: "Russian" },
  { code: "uk", label: "Ukrainian" },
  { code: "tr", label: "Turkish" },
  { code: "ar", label: "Arabic" },
  { code: "hi", label: "Hindi" },
  { code: "ja", label: "Japanese" },
  { code: "ko", label: "Korean" },
  { code: "zh", label: "Chinese" },
];

// ---------------------------------------------------------------------------
// Text to speech (native sherpa-onnx in the Rust backend)
// ---------------------------------------------------------------------------

export type TtsMode = "finish" | "paragraphs" | "phrases";

export interface SpeakCallbacks {
  onSegment?: (text: string) => void;
  onEnd?: () => void;
  onError?: (message: string) => void;
}

/// Split a reply according to the user's speech granularity.
export function splitForMode(text: string, mode: TtsMode): string[] {
  const clean = stripMarkdown(text).replace(/[ \t]+/g, " ").trim();
  if (!clean) return [];
  if (mode === "finish") return [clean];
  if (mode === "paragraphs") {
    return clean
      .split(/\n\s*\n/)
      .map((s) => s.trim())
      .filter(Boolean);
  }
  // phrases: sentence-ish units, merged when very short.
  const raw = clean.split(/(?<=[.!?…;:])\s+/);
  const out: string[] = [];
  let current = "";
  for (const part of raw) {
    current = current ? `${current} ${part}` : part;
    if (current.length >= 40) {
      out.push(current);
      current = "";
    }
  }
  if (current.trim()) out.push(current.trim());
  return out;
}

interface SynthesisResult {
  path: string;
  url: string;
  sampleRate: number;
  durationMs: number;
  provider: string;
}

let activeStop: (() => void) | null = null;

/// Stop any speech currently playing or being synthesized.
export function stopSpeech(): void {
  activeStop?.();
  activeStop = null;
}

// The native runtime writes the WAV into the model store; the model:// protocol
// serves it to the WebView.
async function synthesize(
  text: string,
  modelId: string,
  speakerId: number
): Promise<SynthesisResult> {
  return invoke<SynthesisResult>("tts_speak", {
    text,
    modelId,
    speakerId,
    speed: 1.0,
    provider: ttsProvider(modelId),
  });
}

/// Speak the whole text as one job: synthesis runs ahead of playback.
export async function speakText(
  text: string,
  modelId: string,
  mode: TtsMode,
  callbacks: SpeakCallbacks = {}
): Promise<void> {
  stopSpeech();
  const chunks = splitForMode(text, mode);
  if (chunks.length === 0) return;
  const speakerId = Number(localStorage.getItem(`sabaguy.ttsSpeaker.${modelId}`) ?? 0);

  let stopped = false;
  const queue: string[] = [];
  let playing = false;
  let current: HTMLAudioElement | null = null;
  activeStop = () => {
    stopped = true;
    queue.length = 0;
    current?.pause();
  };

  const playNext = async () => {
    if (playing) return;
    playing = true;
    while (queue.length > 0 && !stopped) {
      const url = queue.shift()!;
      current = new Audio(url);
      await new Promise<void>((resolve) => {
        const audio = current!;
        audio.onended = () => resolve();
        audio.onerror = () => resolve();
        audio.play().catch(() => resolve());
      });
    }
    playing = false;
  };

  try {
    for (const chunk of chunks) {
      if (stopped) return;
      callbacks.onSegment?.(chunk);
      const result = await synthesize(chunk, modelId, speakerId);
      queue.push(result.url);
      void playNext();
    }
    callbacks.onEnd?.();
  } catch (e) {
    callbacks.onError?.(String(e));
  }
}

/// One-shot speech for the chat speak toggle.
export function speakWithNative(text: string, modelId = selectedId("tts")): void {
  void speakText(text, modelId, "finish");
}

// ---------------------------------------------------------------------------
// Speech to text (ruNNtime)
// ---------------------------------------------------------------------------

type Stt = Awaited<ReturnType<typeof createSpeechToText>>;

let sttPromise: Promise<Stt> | null = null;
let runntimeReady: Promise<void> | null = null;

/// ruNNtime needs a WebGPU device registered before any model runs.
async function ensureRunntime(): Promise<void> {
  if (!runntimeReady) {
    runntimeReady = (async () => {
      if (!("gpu" in navigator)) {
        throw new Error("WebGPU is not available in this WebView");
      }
      const tgpu = (await import("typegpu")).default;
      const root = await tgpu.init();
      initRunntime(root);
    })();
    runntimeReady.catch(() => {
      runntimeReady = null;
    });
  }
  return runntimeReady;
}

export function sttReady(): Promise<Stt> {
  if (!sttPromise) {
    sttPromise = (async () => {
      await ensureRunntime();
      const option = selectedOption("stt");
      const modelFile = option.files.find((f) => f.path.endsWith("model.safetensors"));
      const tokenizerFile = option.files.find((f) => f.path.endsWith("tokenizer.json"));
      if (!modelFile || !tokenizerFile) {
        throw new Error(`the ${option.label} model is incomplete`);
      }
      return createSpeechToText({
        arch: option.arch,
        modelPath: modelUrl(modelFile.path),
        tokenizerPath: modelUrl(tokenizerFile.path),
      });
    })();
    sttPromise.catch(() => {
      sttPromise = null;
    });
  }
  return sttPromise;
}

export interface ListenOptions {
  language: string;
  onPartial: (text: string) => void;
  /// Called once the speaker pauses (auto-send) with the final text.
  onSilence: (text: string) => void;
  /// Human-readable progress or error, for the call notice line.
  onStatus?: (text: string) => void;
}

export interface ListenHandle {
  stop: () => Promise<string>;
}

/// Average-decimate any input rate down to the 16 kHz speech models take.
export function resampleTo16k(input: Float32Array, fromRate: number): Float32Array<ArrayBuffer> {
  const target = 16_000;
  if (Math.abs(fromRate - target) < 1) {
    return new Float32Array(input) as Float32Array<ArrayBuffer>;
  }
  const ratio = fromRate / target;
  const length = Math.max(1, Math.floor(input.length / ratio));
  const out = new Float32Array(length);
  for (let i = 0; i < length; i++) {
    const start = Math.floor(i * ratio);
    const end = Math.min(input.length, Math.floor((i + 1) * ratio));
    let sum = 0;
    for (let j = start; j < end; j++) sum += input[j];
    out[i] = sum / Math.max(1, end - start);
  }
  return out as Float32Array<ArrayBuffer>;
}

/// Opens the microphone, streams 16 kHz samples into the selected model and
/// reports partial transcripts. Auto-sends after ~2.2 s of silence.
export async function startListening(options: ListenOptions): Promise<ListenHandle> {
  options.onStatus?.("loading speech model…");
  const stt = await sttReady();
  // Use the default sample rate: forcing 16 kHz can silence a MediaStream
  // source on some Chromium builds. Resample in JS instead.
  const ctx = new AudioContext();
  if (ctx.state === "suspended") await ctx.resume().catch(() => {});
  const media = await navigator.mediaDevices.getUserMedia({ audio: true });
  const source = ctx.createMediaStreamSource(media);
  const processor = ctx.createScriptProcessor(4096, 1, 1);
  const inputRate = ctx.sampleRate;

  // Moonshine models only speak English; reject other codes silently otherwise.
  const arch = selectedOption("stt").arch;
  const language = arch && arch.startsWith("moonshine") ? "en" : options.language;
  const iterator = stt.stream({ language: language as never });
  let latest = "";
  let finished = false;
  let resolveStreamDone: () => void = () => {};
  const streamDone = new Promise<void>((resolve) => {
    resolveStreamDone = resolve;
  });

  (async () => {
    try {
      for await (const update of iterator) {
        const u = update as { committed?: string; nonCommitted?: string };
        const text = `${u.committed ?? ""} ${u.nonCommitted ?? ""}`.trim();
        if (text) {
          // Keep the last text even after a stop: the final update arrives
          // when the stream commits.
          latest = text;
          options.onPartial(text);
        }
      }
    } catch (e) {
      options.onStatus?.(`stream error: ${String(e)}`);
    } finally {
      resolveStreamDone();
    }
  })();

  let spoke = false;
  let lastVoice = performance.now();
  const startedAt = performance.now();
  let raf = 0;

  const finish = async (): Promise<string> => {
    if (finished) return latest;
    finished = true;
    cancelAnimationFrame(raf);
    processor.disconnect();
    source.disconnect();
    media.getTracks().forEach((t) => t.stop());
    stt.streamStop();
    // Give the model a moment to commit its final sentence.
    await Promise.race([
      streamDone,
      new Promise<void>((resolve) => setTimeout(resolve, 2500)),
    ]);
    await ctx.close().catch(() => {});
    return latest;
  };

  const tick = () => {
    if (finished) return;
    const now = performance.now();
    if (spoke && now - lastVoice > 2200) {
      const text = latest.trim();
      finish().then(() => options.onSilence(text));
      return;
    }
    if (now - startedAt > 60_000) {
      finish().then(() => options.onSilence(latest.trim()));
      return;
    }
    raf = requestAnimationFrame(tick);
  };

  processor.onaudioprocess = (event) => {
    const samples = event.inputBuffer.getChannelData(0);
    // Keep the output silent; only the input is used.
    event.outputBuffer.getChannelData(0).fill(0);
    if (finished) return;
    stt.streamInsert(resampleTo16k(samples, inputRate));
    let sum = 0;
    for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
    if (Math.sqrt(sum / samples.length) > 0.02) {
      spoke = true;
      lastVoice = performance.now();
    }
  };
  source.connect(processor);
  processor.connect(ctx.destination);
  raf = requestAnimationFrame(tick);

  return { stop: finish };
}
