//! What happens to a dictation's text before it pastes: Global's steps and
//! the modes chosen by application or website.

use serde::{Deserialize, Serialize};

use super::{KeyboardModelChoice, TextReplacement};
use crate::dictation::vocabulary::{VocabularyEntry, serialize_saved};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct DictationProcessingSettings {
    pub default_mode: DictationMode,
    pub modes: Vec<DictationMode>,
}

impl Default for DictationProcessingSettings {
    fn default() -> Self {
        Self {
            default_mode: DictationMode {
                name: "Global".into(),
                ..Default::default()
            },
            modes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct DictationMode {
    pub name: String,
    pub applications: Vec<String>,
    pub browser_hosts: Vec<String>,
    pub replacements: Vec<TextReplacement>,
    pub transformations: Vec<String>,
    pub post_processing: DictationPostProcessing,
    /// The speech model and language this mode selects while it matches the
    /// foreground app (Labs › Switch model with app). None means don't switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech: Option<KeyboardModelChoice>,
    /// Names heard and spelled here ahead of the shared vocabulary.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "serialize_saved"
    )]
    pub vocabulary: Vec<VocabularyEntry>,
    /// Rewrite this mode's dictations into plain, neutral wording on this Mac
    /// (Labs › Neutral voice, macOS). Off for every existing mode.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub neutral_voice: bool,
    /// Restructure this mode's dictations into a short prompt for a coding
    /// agent on this Mac (Labs › Rewrite as a prompt, macOS). Off for every
    /// existing mode.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prompt_rewrite: bool,
}

/// Persisted OpenCode rewrite settings for one mode.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct DictationPostProcessing {
    pub enabled: bool,
    pub prompt: String,
    /// Optional `provider/model` key from the OpenCode catalog.
    pub model: Option<String>,
    pub variant: Option<String>,
    pub deadline_seconds: u64,
    /// Dictations under this many words paste without the rewrite (Labs ›
    /// Paste short dictations fast). 0, every existing mode's
    /// value, always rewrites.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skip_under_words: u32,
    /// Send this mode's rewrite to the owner's own OpenAI-compatible cleanup
    /// endpoint (OpenRouter by default) instead of OpenCode. Off for every
    /// existing mode; also gated by Labs › Remote dictation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cleanup_byok: bool,
    /// Model ID sent to the cleanup endpoint, for example
    /// `qwen/qwen3.8-flash`. Empty cannot rewrite through the provider.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cleanup_model: String,
    /// Let the direct cleanup model use its thinking/reasoning mode. Off by
    /// default: reasoning models can otherwise spend most of a dictation's
    /// cleanup deadline thinking before returning any text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cleanup_thinking: bool,
}

fn is_zero(words: &u32) -> bool {
    *words == 0
}

impl Default for DictationPostProcessing {
    fn default() -> Self {
        Self {
            enabled: false,
            prompt: "Rewrite the transcript into clear, natural text while preserving the speaker's intended meaning.".into(),
            model: None,
            variant: None,
            deadline_seconds: 30,
            skip_under_words: 0,
            cleanup_byok: false,
            cleanup_model: String::new(),
            cleanup_thinking: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DictationMode;

    /// A mode saved before Labs › Neutral voice has no field, and loads with
    /// the stage off.
    #[test]
    fn a_mode_without_neutral_voice_loads_it_off() {
        let mode: DictationMode = serde_json::from_str(
            r#"{"name":"Chat","applications":["Slack"],"replacements":[],"transformations":[]}"#,
        )
        .unwrap();
        assert!(!mode.neutral_voice);
        assert!(!mode.prompt_rewrite);
    }

    #[test]
    fn a_mode_keeps_its_short_dictation_cutoff() {
        let mode: DictationMode = serde_json::from_str(
            r#"{"name":"Terminal","post_processing":{"enabled":true,"skip_under_words":30}}"#,
        )
        .unwrap();
        assert_eq!(mode.post_processing.skip_under_words, 30);
        let saved = serde_json::to_value(&mode).unwrap();
        assert_eq!(saved["post_processing"]["skip_under_words"], 30);
        let off = serde_json::to_value(DictationMode::default()).unwrap();
        assert!(off["post_processing"].get("skip_under_words").is_none());
    }

    #[test]
    fn a_mode_keeps_its_prompt_rewrite_choice() {
        let mode: DictationMode =
            serde_json::from_str(r#"{"name":"Terminal","prompt_rewrite":true}"#).unwrap();
        assert!(mode.prompt_rewrite);
        let saved = serde_json::to_value(&mode).unwrap();
        assert_eq!(saved["prompt_rewrite"], true);
        let off = serde_json::to_value(DictationMode::default()).unwrap();
        assert!(off.get("prompt_rewrite").is_none());
    }

    #[test]
    fn a_mode_keeps_its_neutral_voice_choice() {
        let mode: DictationMode =
            serde_json::from_str(r#"{"name":"Chat","neutral_voice":true}"#).unwrap();
        assert!(mode.neutral_voice);
        let saved = serde_json::to_value(&mode).unwrap();
        assert_eq!(saved["neutral_voice"], true);
    }

    /// An off mode writes no key, so an existing settings file isn't
    /// rewritten with `"neutral_voice": false`.
    #[test]
    fn an_off_mode_serializes_without_neutral_voice() {
        let saved = serde_json::to_value(DictationMode::default()).unwrap();
        assert!(saved.get("neutral_voice").is_none());
    }

    #[test]
    fn a_mode_keeps_its_direct_cleanup_choice_and_old_modes_default_off() {
        let old: DictationMode = serde_json::from_str(
            r#"{"name":"Notes","post_processing":{"enabled":true,"model":"openai/gpt-5.4-nano"}}"#,
        )
        .unwrap();
        assert!(!old.post_processing.cleanup_byok);
        assert!(old.post_processing.cleanup_model.is_empty());
        assert!(!old.post_processing.cleanup_thinking);

        let mode: DictationMode = serde_json::from_str(
            r#"{"name":"Notes","post_processing":{"enabled":true,"cleanup_byok":true,"cleanup_model":"qwen/qwen3.8-flash","cleanup_thinking":true}}"#,
        )
        .unwrap();
        assert!(mode.post_processing.cleanup_byok);
        assert_eq!(mode.post_processing.cleanup_model, "qwen/qwen3.8-flash");
        assert!(mode.post_processing.cleanup_thinking);
        let saved = serde_json::to_value(&mode).unwrap();
        assert_eq!(saved["post_processing"]["cleanup_byok"], true);
        assert_eq!(
            saved["post_processing"]["cleanup_model"],
            "qwen/qwen3.8-flash"
        );
        assert_eq!(saved["post_processing"]["cleanup_thinking"], true);
        let off = serde_json::to_value(DictationMode::default()).unwrap();
        assert!(off["post_processing"].get("cleanup_byok").is_none());
        assert!(off["post_processing"].get("cleanup_model").is_none());
        assert!(off["post_processing"].get("cleanup_thinking").is_none());
    }
}
