//! Grapheme-to-phoneme for Piper/VITS voices.
//!
//! sherpa-onnx 2.x no longer runs espeak internally for VITS models: it wants
//! phoneme tokens (or a lexicon). piper-plus-g2p provides the IPA tokens and we
//! hand them to sherpa as the `tokens` generation option.
//!
//! The English phonemizer reads `cmudict_data.json`; a copy is embedded in the
//! binary and materialized on first use so no install step is needed.

use piper_plus_g2p::Phonemizer;

fn ensure_cmudict() -> anyhow::Result<()> {
    if std::env::var_os("CMUDICT_PATH").is_some() {
        return Ok(());
    }
    let dir = std::env::temp_dir().join("sabaguy-g2p");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("cmudict_data.json");
    if !path.exists() {
        std::fs::write(&path, include_str!("../data/cmudict_data.json"))?;
    }
    std::env::set_var("CMUDICT_PATH", &path);
    Ok(())
}

/// Phonemize text into model-agnostic IPA tokens for one language.
pub fn phonemize(text: &str, language: &str) -> anyhow::Result<Vec<String>> {
    let lang = language.to_lowercase();
    let mut registry = piper_plus_g2p::PhonemizerRegistry::new();
    match lang.as_str() {
        "pt" => registry.register(
            "pt",
            Box::new(piper_plus_g2p::portuguese::PortuguesePhonemizer::new()),
        ),
        "es" => registry.register(
            "es",
            Box::new(piper_plus_g2p::spanish::SpanishPhonemizer::new()),
        ),
        "fr" => registry.register(
            "fr",
            Box::new(piper_plus_g2p::french::FrenchPhonemizer::new()),
        ),
        _ => {
            ensure_cmudict()?;
            registry.register(
                "en",
                Box::new(
                    piper_plus_g2p::english::EnglishPhonemizer::new()
                        .map_err(|e| anyhow::anyhow!("english dictionary: {e}"))?,
                ),
            );
        }
    }
    let key = match lang.as_str() {
        "pt" | "es" | "fr" => lang.as_str(),
        _ => "en",
    };
    let phonemizer = registry
        .get(key)
        .ok_or_else(|| anyhow::anyhow!("no phonemizer for '{language}'"))?;
    let (tokens, _prosody) = phonemizer
        .phonemize_with_prosody(text)
        .map_err(|e| anyhow::anyhow!("phonemization failed: {e}"))?;
    Ok(tokens)
}
