// Speech input/output helpers.
//
// TTS: Windows speech synthesis (fully local, no download).
// STT: push-to-talk recording re-encoded as WAV and sent to an audio-capable
// model, or ruNNtime Live Captions when a runtime bundle is dropped into
// public/runntime/.

export function stripMarkdown(text: string): string {
  return text
    .replace(/```[\s\S]*?```/g, " code block ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^[#>\-\s*]+/gm, "")
    .replace(/[*_]{1,2}([^*_]+)[*_]{1,2}/g, "$1")
    .trim();
}

export interface SpeakOptions {
  rate?: number;
  pitch?: number;
  voice?: string;
}

export function listVoices(): SpeechSynthesisVoice[] {
  return window.speechSynthesis?.getVoices() ?? [];
}

export function speak(text: string, options: SpeakOptions = {}): void {
  if (!window.speechSynthesis) return;
  const clean = stripMarkdown(text).slice(0, 900);
  if (!clean) return;
  const utterance = new SpeechSynthesisUtterance(clean);
  if (options.rate) utterance.rate = options.rate;
  if (options.pitch) utterance.pitch = options.pitch;
  if (options.voice) {
    const voice = listVoices().find((v) => v.name === options.voice);
    if (voice) utterance.voice = voice;
  }
  window.speechSynthesis.speak(utterance);
}

export function stopSpeaking(): void {
  window.speechSynthesis?.cancel();
}

/// Re-encode recorded audio as 16-bit WAV so audio models accept it.
export async function encodeWav(blob: Blob): Promise<string> {
  const buf = await blob.arrayBuffer();
  const ctx = new AudioContext();
  const decoded = await ctx.decodeAudioData(buf);
  const pcm = decoded.getChannelData(0);
  const rate = decoded.sampleRate;
  const view = new DataView(new ArrayBuffer(44 + pcm.length * 2));
  const write = (off: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i));
  };
  write(0, "RIFF");
  view.setUint32(4, 36 + pcm.length * 2, true);
  write(8, "WAVE");
  write(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  write(36, "data");
  view.setUint32(40, pcm.length * 2, true);
  let off = 44;
  for (let i = 0; i < pcm.length; i++) {
    const s = Math.max(-1, Math.min(1, pcm[i]));
    view.setInt16(off, s < 0 ? s * 0x8000 : s * 0x7fff, true);
    off += 2;
  }
  const bytes = new Uint8Array(view.buffer);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 32768) {
    bin += String.fromCharCode(...bytes.subarray(i, i + 32768));
  }
  return "data:audio/wav;base64," + btoa(bin);
}

export interface Recorder {
  stop: () => Promise<string | null>;
}

export async function startRecording(): Promise<Recorder> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  const recorder = new MediaRecorder(stream);
  const chunks: Blob[] = [];
  recorder.ondataavailable = (e) => {
    if (e.data.size > 0) chunks.push(e.data);
  };
  recorder.start(250);
  return {
    stop: () =>
      new Promise<string | null>((resolve) => {
        recorder.onstop = async () => {
          stream.getTracks().forEach((t) => t.stop());
          try {
            resolve(await encodeWav(new Blob(chunks)));
          } catch {
            resolve(null);
          }
        };
        recorder.stop();
      }),
  };
}

// ---------------------------------------------------------------------------
// ruNNtime adapter
//
// Software Mansion's ruNNtime runs on-device models (Reverb-TTS, Live
// Captions) in web apps. The bundle is not vendored here: drop its files into
// public/runntime/ (index.js at minimum) and the adapters below use it when
// its exported factory names are available. The exact API is discovered
// defensively because it is not stable across ruNNtime versions.
// ---------------------------------------------------------------------------

type RunntimeModule = Record<string, unknown>;

let cachedModule: RunntimeModule | null | undefined;

export async function loadRunntime(): Promise<RunntimeModule | null> {
  if (cachedModule !== undefined) return cachedModule;
  try {
    // Non-literal specifier: resolved at runtime from the public folder, not by Vite/TS.
    const runtimeUrl: string = "/runntime/index.js";
    const mod = (await import(/* @vite-ignore */ runtimeUrl)) as RunntimeModule;
    cachedModule = mod;
  } catch {
    cachedModule = null;
  }
  return cachedModule;
}

export async function runntimeAvailable(): Promise<boolean> {
  return (await loadRunntime()) !== null;
}

export interface LiveCaptions {
  stop: () => void;
}

/// Start live captions with ruNNtime when its bundle exposes a captions/STT
/// factory. Returns null when unavailable so the caller can fall back.
export async function startRunntimeCaptions(
  onText: (text: string, final: boolean) => void
): Promise<LiveCaptions | null> {
  const mod = await loadRunntime();
  if (!mod) return null;
  const factory = (mod.createLiveCaptions ??
    mod.createSpeechToText ??
    mod.createASR) as undefined | ((...args: unknown[]) => unknown);
  if (typeof factory !== "function") return null;
  try {
    const instance = (await factory()) as Record<string, unknown> | null;
    if (!instance) return null;
    const on = instance.on ?? instance.addEventListener;
    const start = instance.start;
    const stop = instance.stop ?? instance.close;
    if (typeof on === "function") {
      (on as (event: string, cb: (payload: unknown) => void) => void).call(
        instance,
        "result",
        (payload: unknown) => {
          const p = payload as { text?: string; isFinal?: boolean };
          onText(String(p?.text ?? ""), Boolean(p?.isFinal));
        }
      );
    }
    if (typeof start === "function") await (start as () => Promise<void>).call(instance);
    return {
      stop: () => {
        if (typeof stop === "function") (stop as () => void).call(instance);
      },
    };
  } catch {
    return null;
  }
}
/// Speaks streamed text sentence by sentence instead of waiting for the full
/// reply, reporting word boundaries so captions can follow along.
export class StreamingSpeaker {
  private buffer = "";
  private voiceName?: string;
  private onWord?: (segment: string, charIndex: number, word: string) => void;
  private onSegment?: (segment: string) => void;

  constructor(opts: {
    voice?: string;
    onWord?: (segment: string, charIndex: number, word: string) => void;
    onSegment?: (segment: string) => void;
  } = {}) {
    this.voiceName = opts.voice;
    this.onWord = opts.onWord;
    this.onSegment = opts.onSegment;
  }

  push(delta: string): void {
    this.buffer += delta;
    // Speak as soon as a sentence (or a long clause) is complete.
    for (;;) {
      const match = this.buffer.match(/[.!?…](\s|$)|\n/);
      if (match && match.index !== undefined) {
        const end = match.index + match[0].length;
        const segment = this.buffer.slice(0, end);
        this.buffer = this.buffer.slice(end);
        this.speak(segment);
        continue;
      }
      if (this.buffer.length > 140) {
        const cut = this.buffer.lastIndexOf(" ", 140);
        const take = cut > 40 ? cut : this.buffer.length;
        const segment = this.buffer.slice(0, take);
        this.buffer = this.buffer.slice(take);
        this.speak(segment);
        continue;
      }
      break;
    }
  }

  flush(): void {
    if (this.buffer.trim()) {
      this.speak(this.buffer);
      this.buffer = "";
    }
  }

  stop(): void {
    this.buffer = "";
    stopSpeaking();
  }

  private speak(raw: string): void {
    const clean = stripMarkdown(raw).trim();
    if (!clean || !window.speechSynthesis) return;
    const utterance = new SpeechSynthesisUtterance(clean);
    if (this.voiceName) {
      const voice = listVoices().find((v) => v.name === this.voiceName);
      if (voice) utterance.voice = voice;
    }
    utterance.onboundary = (event) => {
      if (event.name && event.name !== "word") return;
      const rest = clean.slice(event.charIndex);
      const word = (rest.match(/^\S+/) ?? [""])[0];
      this.onWord?.(clean, event.charIndex, word);
    };
    this.onSegment?.(clean);
    window.speechSynthesis.speak(utterance);
  }
}
