//! Native text-to-speech through the sherpa-onnx runtime.
//!
//! A real C++ inference engine statically linked into the app (multi-threaded
//! ONNX Runtime, optional GPU provider) rather than WASM in the WebView, so
//! synthesis never stalls the UI thread.
//!
//! Voice models are downloaded into the model store and loaded from disk:
//! `%APPDATA%\sabaguy\models\tts\<model-id>\...`. Kokoro voices (model +
//! voices.bin + tokens + lexicons) and Piper/VITS voices are both supported.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig,
    OfflineTtsVitsModelConfig,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsInfo {
    pub sample_rate: u32,
    pub num_speakers: u32,
    pub provider: String,
}

pub struct TtsEngine {
    loaded: parking_lot::Mutex<Option<Loaded>>,
}

struct Loaded {
    key: String,
    tts: OfflineTts,
    provider: String,
    /// VITS voices need phoneme tokens unless they ship a lexicon.
    is_vits: bool,
    has_lexicon: bool,
}

fn ignore_audio(_samples: &[f32], _progress: f32) -> bool {
    true
}

fn find_file(root: &Path, predicate: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, predicate) {
                return Some(found);
            }
        } else if predicate(&path) {
            return Some(path);
        }
    }
    None
}

fn find_files(root: &Path, predicate: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    fn walk(dir: &Path, predicate: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, predicate, out);
            } else if predicate(&path) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, predicate, &mut out);
    out.sort();
    out
}

fn find_dir(root: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().map(|n| n == name).unwrap_or(false) {
                return Some(path);
            }
            if let Some(found) = find_dir(&path, name) {
                return Some(found);
            }
        }
    }
    None
}

fn build_config(model_dir: &Path, provider: &str, threads: i32) -> anyhow::Result<OfflineTtsConfig> {
    let onnx = find_file(model_dir, &|p| {
        p.extension()
            .map(|e| e.eq_ignore_ascii_case("onnx"))
            .unwrap_or(false)
    })
    .ok_or_else(|| anyhow::anyhow!("no .onnx model found in {}", model_dir.display()))?;
    let tokens = find_file(model_dir, &|p| {
        p.file_name().map(|n| n == "tokens.txt").unwrap_or(false)
    })
    .ok_or_else(|| anyhow::anyhow!("no tokens.txt found in {}", model_dir.display()))?;
    let data_dir = find_dir(model_dir, "espeak-ng-data");
    let dict_dir = find_dir(model_dir, "dict");
    let voices = find_file(model_dir, &|p| {
        p.file_name().map(|n| n == "voices.bin").unwrap_or(false)
    });
    // Every lexicon file is passed as one comma-separated list, as the
    // upstream examples do (e.g. lexicon-us-en.txt,lexicon-zh.txt).
    let lexicons = find_files(model_dir, &|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with("lexicon") && n.ends_with(".txt"))
            .unwrap_or(false)
    });

    let mut config = OfflineTtsConfig::default();
    let mut model_config = OfflineTtsModelConfig {
        num_threads: threads,
        debug: std::env::var("SABAGUY_TTS_DEBUG").is_ok(),
        provider: Some(provider.to_string()),
        ..Default::default()
    };

    if let Some(voices) = voices {
        // Kokoro: speaker embeddings plus lexicons (and optionally espeak data).
        let (lexicon_value, data_value, dict_value) = if lexicons.is_empty() {
            (None, data_dir.map(|p| p.display().to_string()), dict_dir.map(|p| p.display().to_string()))
        } else {
            (
                Some(
                    lexicons
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                None,
                None,
            )
        };
        model_config.kokoro = OfflineTtsKokoroModelConfig {
            model: Some(onnx.display().to_string()),
            voices: Some(voices.display().to_string()),
            tokens: Some(tokens.display().to_string()),
            data_dir: data_value,
            lexicon: lexicon_value,
            dict_dir: dict_value,
            ..Default::default()
        };
    } else {
        // Piper/VITS.
        let lexicon = lexicons.first().map(|p| p.display().to_string());
        model_config.vits = OfflineTtsVitsModelConfig {
            model: Some(onnx.display().to_string()),
            tokens: Some(tokens.display().to_string()),
            data_dir: data_dir.map(|p| p.display().to_string()),
            lexicon,
            dict_dir: dict_dir.map(|p| p.display().to_string()),
            ..Default::default()
        };
    }
    config.model = model_config;
    Ok(config)
}

impl TtsEngine {
    pub fn new() -> Self {
        Self {
            loaded: parking_lot::Mutex::new(None),
        }
    }

    fn threads() -> i32 {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(8) as i32
    }

    /// Load (or reuse) the voice model. Falls back to the CPU provider when a
    /// GPU provider is unavailable, and reports which one is in use.
    pub fn ensure(&self, model_dir: &Path, provider: &str) -> anyhow::Result<TtsInfo> {
        let threads: i32 = std::env::var("SABAGUY_TTS_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(Self::threads);
        let key = format!("{}|{provider}|{threads}", model_dir.display());
        let mut guard = self.loaded.lock();
        if let Some(loaded) = guard.as_ref() {
            if loaded.key == key {
                return Ok(TtsInfo {
                    sample_rate: loaded.tts.sample_rate() as u32,
                    num_speakers: loaded.tts.num_speakers() as u32,
                    provider: loaded.provider.clone(),
                });
            }
        }

        let mut used_provider = provider.to_string();
        let config = build_config(model_dir, provider, threads)?;
        let tts = match OfflineTts::create(&config) {
            Some(tts) => tts,
            None if provider != "cpu" => {
                // GPU provider unavailable in this build: fall back.
                used_provider = "cpu".to_string();
                let config = build_config(model_dir, "cpu", threads)?;
                OfflineTts::create(&config).ok_or_else(|| {
                    anyhow::anyhow!(
                        "the speech engine could not load {} - is the model complete?",
                        model_dir.display()
                    )
                })?
            }
            None => anyhow::bail!(
                "the speech engine could not load {} - is the model complete?",
                model_dir.display()
            ),
        };
        let info = TtsInfo {
            sample_rate: tts.sample_rate() as u32,
            num_speakers: tts.num_speakers() as u32,
            provider: used_provider.clone(),
        };
        let is_vits = !model_dir
            .join("voices.bin")
            .exists()
            && find_file(model_dir, &|p| {
                p.file_name().map(|n| n == "voices.bin").unwrap_or(false)
            })
            .is_none();
        *guard = Some(Loaded {
            key,
            tts,
            provider: used_provider,
            is_vits,
            has_lexicon: find_file(model_dir, &|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("lexicon") && n.ends_with(".txt"))
                    .unwrap_or(false)
            })
            .is_some(),
        });
        Ok(info)
    }

    pub fn synthesize(
        &self,
        text: &str,
        speed: f32,
        speaker: i32,
        language: Option<&str>,
    ) -> anyhow::Result<(Vec<f32>, u32)> {
        let guard = self.loaded.lock();
        let loaded = guard
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no voice model is loaded"))?;
        let mut config = GenerationConfig {
            speed,
            sid: speaker,
            ..Default::default()
        };
        // VITS has no internal text frontend in sherpa 2.x: phonemize here and
        // pass unicode codepoints of the phoneme string with empty text - the
        // documented piper-phonemize flow.
        let mut input = text;
        if loaded.is_vits && !loaded.has_lexicon {
            let tokens = crate::g2p::phonemize(text, language.unwrap_or("en"))?;
            let sentence: String = tokens.concat();
            config.phoneme_codepoints = Some(vec![sentence.chars().map(|c| c as i32).collect()]);
            input = "";
        }
        let audio = loaded
            .tts
            .generate_with_config(input, &config, Some(ignore_audio as fn(&[f32], f32) -> bool))
            .ok_or_else(|| anyhow::anyhow!("speech synthesis failed"))?;
        Ok((audio.samples().to_vec(), audio.sample_rate() as u32))
    }
}
