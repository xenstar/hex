//! OpenRouter speech-to-text fields that MAI-Transcribe 2.5 and Voxtral use.
//!
//! Hex's generic OpenAI transcription path sends a Whisper-style `prompt`.
//! OpenRouter documents that MAI ignores `prompt` and expects `language` plus
//! repeated `keyterms[]`. Sending keyterms to a model that does not advertise
//! them returns HTTP 400, so this module gates those fields by model ID.

use super::multipart::{Prepared, check_upload_size};
use super::random_hex_id;

const KEYTERM_LIMIT: usize = 1000;
const KEYTERM_MAX_CHARS: usize = 100;

const KEYTERM_MODELS: &[&str] = &[
    "microsoft/mai-transcribe-2.5",
    "mistralai/voxtral-small-transcribe-3-0",
    "mistralai/voxtral-mini-transcribe-3-1",
];

pub(super) fn is_openrouter(provider_id: &str, base_url: &str) -> bool {
    provider_id.trim() == "openrouter" || base_url.contains("openrouter.ai")
}

pub(super) fn language_hint(language: &str) -> Option<String> {
    let trimmed = language.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }
    let hint = trimmed
        .split(['-', '_'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    (!hint.is_empty()).then_some(hint)
}

pub(super) fn supports_keyterms(model: &str) -> bool {
    KEYTERM_MODELS.iter().any(|known| *known == model)
}

pub(super) fn normalize_keyterms(hotwords: Option<&str>, model: &str) -> Vec<String> {
    if !supports_keyterms(model) {
        return Vec::new();
    }
    let Some(hotwords) = hotwords else {
        return Vec::new();
    };
    let mut cleaned = Vec::new();
    for raw in hotwords.split(['\n', ',']) {
        let term: String = raw.trim().chars().take(KEYTERM_MAX_CHARS).collect();
        if term.is_empty() {
            continue;
        }
        if cleaned
            .iter()
            .any(|kept: &String| kept.eq_ignore_ascii_case(&term))
        {
            continue;
        }
        cleaned.push(term);
        if cleaned.len() >= KEYTERM_LIMIT {
            break;
        }
    }
    cleaned
}

pub(super) fn prepare(
    model: &str,
    wav: &[u8],
    language: Option<&str>,
    keyterms: &[String],
    prompt: Option<&str>,
) -> Result<Prepared, String> {
    let language = language.and_then(language_hint);
    let prompt = if keyterms.is_empty() {
        prompt.map(str::trim).filter(|text| !text.is_empty())
    } else {
        None
    };
    let mut parts = 3; // model, response_format, file
    if language.is_some() {
        parts += 1;
    }
    if prompt.is_some() {
        parts += 1;
    }
    parts += keyterms.len();
    loop {
        let boundary = random_hex_id()?;
        let body = encode(&boundary, model, language.as_deref(), keyterms, prompt, wav);
        if occurrences(&body, boundary.as_bytes()) > parts + 1 {
            continue;
        }
        check_upload_size(body.len())?;
        return Ok(Prepared {
            boundary,
            body,
            parts,
        });
    }
}

fn encode(
    boundary: &str,
    model: &str,
    language: Option<&str>,
    keyterms: &[String],
    prompt: Option<&str>,
    wav: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav.len() + 512 + keyterms.len() * 64);
    field(&mut body, boundary, "model", model);
    field(&mut body, boundary, "response_format", "json");
    if let Some(language) = language {
        field(&mut body, boundary, "language", language);
    }
    if let Some(prompt) = prompt {
        field(&mut body, boundary, "prompt", prompt);
    }
    for term in keyterms {
        field(&mut body, boundary, "keyterms[]", term);
    }
    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(
        b"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(b"\r\n--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"--\r\n");
    body
}

fn field(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(b"\"\r\n\r\n");
    body.extend_from_slice(value.as_bytes());
    body.extend_from_slice(b"\r\n");
}

fn occurrences(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mai_and_voxtral_keep_deduplicated_keyterms() {
        for model in KEYTERM_MODELS {
            assert!(supports_keyterms(model));
            assert_eq!(
                normalize_keyterms(Some(" JEV \njev\n\nDokploy"), model),
                vec!["JEV".to_owned(), "Dokploy".to_owned()]
            );
        }
        assert!(!supports_keyterms("cohere/transcribe-2"));
        assert!(normalize_keyterms(Some("JEV"), "cohere/transcribe-2").is_empty());
    }

    #[test]
    fn language_hint_strips_region_and_skips_auto() {
        assert_eq!(language_hint("en-IN").as_deref(), Some("en"));
        assert_eq!(language_hint("zh_CN").as_deref(), Some("zh"));
        assert_eq!(language_hint("auto"), None);
        assert_eq!(language_hint("  "), None);
    }

    #[test]
    fn mai_multipart_sends_language_and_repeated_keyterms_without_prompt() {
        let prepared = prepare(
            "microsoft/mai-transcribe-2.5",
            b"RIFF",
            Some("en-US"),
            &["JEV".into(), "Dokploy".into()],
            Some("hint words"),
        )
        .unwrap();
        let body = String::from_utf8_lossy(&prepared.body);
        assert!(body.contains("name=\"language\""));
        assert!(body.contains("\r\n\r\nen\r\n"));
        assert_eq!(body.matches("name=\"keyterms[]\"").count(), 2);
        assert!(body.contains("JEV"));
        assert!(body.contains("Dokploy"));
        assert!(!body.contains("name=\"prompt\""));
        assert!(!body.contains("hint words"));
    }

    #[test]
    fn unsupported_models_keep_prompt_and_never_send_keyterms() {
        let prepared = prepare(
            "openai/whisper-large-v3",
            b"RIFF",
            Some("en"),
            &normalize_keyterms(Some("JEV"), "openai/whisper-large-v3"),
            Some("JEV"),
        )
        .unwrap();
        let body = String::from_utf8_lossy(&prepared.body);
        assert!(body.contains("name=\"prompt\""));
        assert!(body.contains("JEV"));
        assert!(!body.contains("name=\"keyterms[]\""));
    }
}
