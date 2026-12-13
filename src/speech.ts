// Local speech engines and their model catalog.
//
// Models live in the app's on-disk store (<data dir>/models), served to the
// WebView through the model:// protocol (http://model.localhost). The speech
// model manager installs, selects and deletes them; engines load lazily.
//
// STT: ruNNtime zoo (Whisper multilingual, Moonshine / Moonshine Live English).
// TTS: Kokoro-82M via kokoro-js with multilingual voices.

import { KokoroTTS, TextSplitterStream, env } from "kokoro-js";
import { initRunntime } from "runntime/core";
import { createSpeechToText } from "runntime/zoo";

export const MODEL_ORIGIN = "http://model.localhost";
const KOKORO_MODEL_ID = "onnx-community/Kokoro-82M-v1.0-ONNX";
const KOKORO_DIR = `kokoro/${KOKORO_MODEL_ID}`;

export function modelUrl(path: string): string {
  return `${MODEL_ORIGIN}/${path}`;
}

export interface SpeechFile {
  /// Where the file lives in the model store.
  path: string;
  /// Remote source (Hugging Face).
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
  dtype?: "q8" | "fp16" | "fp32";
  files: SpeechFile[];
  /// Known approximate size in MB (actual sizes come from the store).
  sizeMB?: number;
}

const WHISPER = "https://huggingface.co/software-mansion/runntime-whisper/resolve/main";
const MOONSHINE = "https://huggingface.co/software-mansion/runntime-moonshine/resolve/main";
const MOONSHINE_LIVE = "https://huggingface.co/software-mansion/runntime-moonshine-streaming/resolve/main";
const KOKORO = "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main";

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
      {
        path: "whisper-base/model.safetensors",
        url: `${WHISPER}/base/int8/model.safetensors`,
        bundled: "runntime-models/whisper-base/model.safetensors",
      },
      {
        path: "whisper-base/tokenizer.json",
        url: `${WHISPER}/tokenizer.json`,
        bundled: "runntime-models/whisper-base/tokenizer.json",
      },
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

const kokoroShared: SpeechFile[] = [
  { path: `${KOKORO_DIR}/config.json`, bundled: `${KOKORO_DIR}/config.json` },
  { path: `${KOKORO_DIR}/tokenizer.json`, bundled: `${KOKORO_DIR}/tokenizer.json` },
  { path: `${KOKORO_DIR}/tokenizer_config.json`, bundled: `${KOKORO_DIR}/tokenizer_config.json` },
];

export const TTS_MODELS: SpeechModelOption[] = [
  {
    id: "kokoro-q8",
    label: "Kokoro 82M · q8",
    kind: "tts",
    mode: "light",
    languages: "8 languages",
    description: "Default voice model: fast, small, multilingual voices.",
    dtype: "q8",
    sizeMB: 89,
    files: [
      ...kokoroShared,
      {
        path: `${KOKORO_DIR}/onnx/model_quantized.onnx`,
        url: `${KOKORO}/onnx/model_quantized.onnx`,
        bundled: `${KOKORO_DIR}/onnx/model_quantized.onnx`,
      },
    ],
  },
  {
    id: "kokoro-fp16",
    label: "Kokoro 82M · fp16",
    kind: "tts",
    mode: "balanced",
    languages: "8 languages",
    description: "Higher fidelity voices, roughly double the memory.",
    dtype: "fp16",
    sizeMB: 163,
    files: [
      ...kokoroShared,
      { path: `${KOKORO_DIR}/onnx/model_fp16.onnx`, url: `${KOKORO}/onnx/model_fp16.onnx` },
    ],
  },
  {
    id: "kokoro-fp32",
    label: "Kokoro 82M · fp32",
    kind: "tts",
    mode: "quality",
    languages: "8 languages",
    description: "Full precision. Best quality, slowest and largest.",
    dtype: "fp32",
    sizeMB: 326,
    files: [
      ...kokoroShared,
      { path: `${KOKORO_DIR}/onnx/model.onnx`, url: `${KOKORO}/onnx/model.onnx` },
    ],
  },
];

export function catalog(kind: "stt" | "tts"): SpeechModelOption[] {
  return kind === "stt" ? STT_MODELS : TTS_MODELS;
}

export function selectedId(kind: "stt" | "tts"): string {
  const stored = localStorage.getItem(`sabaguy.${kind}Model`);
  const list = catalog(kind);
  if (stored && list.some((m) => m.id === stored)) return stored;
  return kind === "stt" ? "whisper-base" : "kokoro-q8";
}

export function selectedOption(kind: "stt" | "tts"): SpeechModelOption {
  const id = selectedId(kind);
  return catalog(kind).find((m) => m.id === id) ?? catalog(kind)[0];
}

export function selectModel(kind: "stt" | "tts", id: string): void {
  localStorage.setItem(`sabaguy.${kind}Model`, id);
  if (kind === "stt") sttPromise = null;
  else ttsPromise = null;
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

export interface VoiceOption {
  id: string;
  label: string;
  language: string;
}

export const KOKORO_VOICES: VoiceOption[] = [
  { id: "af_heart", label: "Heart", language: "English (US)" },
  { id: "am_michael", label: "Michael", language: "English (US)" },
  { id: "pf_dora", label: "Dora", language: "Portuguese" },
  { id: "ef_dora", label: "Dora", language: "Spanish" },
  { id: "ff_siwis", label: "Siwis", language: "French" },
  { id: "hf_alpha", label: "Alpha", language: "Hindi" },
  { id: "if_sara", label: "Sara", language: "Italian" },
  { id: "jf_alpha", label: "Alpha", language: "Japanese" },
  { id: "zf_xiaobei", label: "Xiaobei", language: "Chinese" },
];

// ---------------------------------------------------------------------------
// Text to speech (Kokoro)
// ---------------------------------------------------------------------------

let ttsPromise: Promise<KokoroTTS> | null = null;

export function ttsReady(): Promise<KokoroTTS> {
  if (!ttsPromise) {
    ttsPromise = (async () => {
      // kokoro-js only types the subset of env it re-exports; the fields below
      // exist on the transformers.js env object it wraps.
      const tfEnv = env as unknown as {
        allowRemoteModels: boolean;
        allowLocalModels: boolean;
        localModelPath: string;
      };
      tfEnv.allowRemoteModels = false;
      tfEnv.allowLocalModels = true;
      tfEnv.localModelPath = `${MODEL_ORIGIN}/kokoro/`;

      // kokoro-js fetches voices from a fixed Hugging Face URL through the
      // Cache API. Pre-fill that cache from the bundled voice files.
      try {
        const cache = await caches.open("kokoro-voices");
        for (const voice of KOKORO_VOICES) {
          const remote = `https://huggingface.co/${KOKORO_MODEL_ID}/resolve/main/voices/${voice.id}.bin`;
          if (await cache.match(remote)) continue;
          const local = await fetch(`/kokoro/voices/${voice.id}.bin`);
          if (local.ok) {
            await cache.put(remote, new Response(await local.arrayBuffer()));
          }
        }
      } catch {
        /* cache unavailable: voices fall back to the network */
      }

      const option = selectedOption("tts");
      return KokoroTTS.from_pretrained(KOKORO_MODEL_ID, {
        dtype: (option.dtype ?? "q8") as never,
        device: "wasm",
      });
    })();
    ttsPromise.catch(() => {
      ttsPromise = null;
    });
  }
  return ttsPromise;
}

export interface SpeakCallbacks {
  onSegment?: (text: string) => void;
  onEnd?: () => void;
  onError?: (message: string) => void;
}

/// Streams text into Kokoro and plays the audio sentence by sentence.
export class KokoroSpeaker {
  private splitter = new TextSplitterStream();
  private voice: string;
  private callbacks: SpeakCallbacks;
  private ctx: AudioContext | null = null;
  private queue: Float32Array[] = [];
  private playing = false;
  private stopped = false;
  private closed = false;

  constructor(voice: string, callbacks: SpeakCallbacks = {}) {
    this.voice = voice;
    this.callbacks = callbacks;
    void this.start();
  }

  private async start(): Promise<void> {
    try {
      const tts = await ttsReady();
      if (this.stopped) return;
      const stream = tts.stream(this.splitter, { voice: this.voice as never });
      for await (const chunk of stream) {
        if (this.stopped) break;
        this.callbacks.onSegment?.(chunk.text);
        this.queue.push(chunk.audio.audio as Float32Array);
        this.pump();
      }
      this.callbacks.onEnd?.();
    } catch (e) {
      this.callbacks.onError?.(String(e));
    }
  }

  push(delta: string): void {
    if (!this.closed) this.splitter.push(delta);
  }

  flush(): void {
    if (!this.closed) this.splitter.flush();
  }

  stop(): void {
    this.stopped = true;
    this.closed = true;
    this.queue = [];
    try {
      this.splitter.close();
    } catch {
      /* already closed */
    }
    this.ctx?.close().catch(() => {});
    this.ctx = null;
  }

  private pump(): void {
    if (this.playing || this.queue.length === 0) return;
    this.playing = true;
    this.ctx ??= new AudioContext();
    const ctx = this.ctx;
    const playNext = async () => {
      const samples = this.queue.shift();
      if (!samples || this.stopped) {
        this.playing = false;
        return;
      }
      // A context created outside a gesture starts suspended and plays silence.
      if (ctx.state === "suspended") {
        await ctx.resume().catch(() => {});
      }
      const buffer = ctx.createBuffer(1, samples.length, 24_000);
      buffer.copyToChannel(samples as Float32Array<ArrayBuffer>, 0);
      const source = ctx.createBufferSource();
      source.buffer = buffer;
      source.connect(ctx.destination);
      source.onended = () => void playNext();
      source.start();
    };
    void playNext();
  }
}

let singleton: KokoroSpeaker | null = null;

/// One-shot speech for the chat speak toggle.
export function speakWithKokoro(text: string, voice = "af_heart"): void {
  singleton?.stop();
  singleton = new KokoroSpeaker(voice);
  singleton.push(text);
  singleton.flush();
}

export function stopKokoro(): void {
  singleton?.stop();
  singleton = null;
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
/// reports partial transcripts. Auto-sends after ~1.5 s of silence.
export async function startListening(options: ListenOptions): Promise<ListenHandle> {
  options.onStatus?.("loading speech model…");
  const stt = await sttReady();
  options.onStatus?.("model ready · opening microphone…");
  // Use the default sample rate: forcing 16 kHz can silence a MediaStream
  // source on some Chromium builds. Resample to the 16 kHz the model wants.
  const ctx = new AudioContext();
  // A suspended context never fires onaudioprocess, so no samples would flow.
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
    const rms = Math.sqrt(sum / samples.length);
    if (rms > 0.02) {
      spoke = true;
      lastVoice = performance.now();
    }
  };
  source.connect(processor);
  processor.connect(ctx.destination);
  raf = requestAnimationFrame(tick);

  return { stop: finish };
}
// Exported for a quick sanity test; the app itself uses it above.
export function _resampleTest(): boolean {
  const input = new Float32Array(4800).fill(0.5); // 100 ms at 48 kHz
  const out = resampleTo16k(input, 48_000);
  return out.length === 1600 && Math.abs(out[10] - 0.5) < 0.01;
}
