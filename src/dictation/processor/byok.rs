//! Direct cleanup and rewriting with the owner's own OpenRouter-compatible
//! key, without a running OpenCode service.
//!
//! The key comes only from the owner-only `remote-secrets.json` slot the
//! Remote dictation dialog already saves for OpenRouter, never from
//! `settings.json` or command-line arguments. The feature is gated by Labs ›
//! Remote dictation so it stays off for every existing install.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use color_eyre::eyre::{Result, eyre};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Generated, Model, Profile};

/// The OpenRouter API root for chat completions.
pub(super) const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
/// The `remote-secrets.json` provider slot holding the OpenRouter key. The
/// Remote dictation Custom API dialog writes the same slot for provider
/// `openrouter`, so one saved key serves both speech and cleanup.
pub(crate) const OPENROUTER_SLOT: &str = "openrouter";
/// The `remote-secrets.json` slot for a Bailian / DashScope China key.
pub(crate) const DASHSCOPE_SLOT: &str = "dashscope";
const DASHSCOPE_CLEANUP_MODEL: &str = "qwen3.8-flash";
/// OpenRouter chat responses are small; refuse anything over this.
const MAX_RESPONSE: usize = 1024 * 1024;
/// The boundary between the stable cleanup instructions and the per-dictation
/// context. Only the text before this marker is marked as a reusable prefix.
const PROMPT_CACHE_BOUNDARY: &str = "\n\nForeground application:";
/// Prefix for OpenRouter's sticky provider-routing key. The suffix hashes the
/// model and stable prompt prefix so each mode keeps its own warm cache without
/// exposing prompt text or dictation content in logs.
const SESSION_ID_PREFIX: &str = "hex-cleanup-";

/// The model a mode's cleanup request names, for both the request body and
/// the processing observation.
#[derive(Clone, Debug)]
pub(super) struct CleanupTarget {
    model: Model,
    thinking: bool,
}

/// One mode's direct cleanup choices, copied from its persisted post-processing
/// settings when the runtime profile is built.
#[derive(Clone, Default)]
pub(super) struct Cleanup {
    enabled: bool,
    model: String,
    thinking: bool,
}

impl Cleanup {
    pub(super) fn from_settings(settings: &super::PostProcessingSettings) -> Self {
        Self {
            enabled: settings.cleanup_byok,
            model: settings.cleanup_model.clone(),
            thinking: settings.cleanup_thinking,
        }
    }
}

impl CleanupTarget {
    pub(super) fn model(&self) -> &Model {
        &self.model
    }
}

/// The cleanup target for `profile`, when Labs › Remote dictation is on and
/// this mode chose its own provider. A chosen-but-unconfigured target is
/// still returned so the failure is reported instead of silently sending the
/// text to OpenCode.
pub(super) fn target(profile: &Profile) -> Option<CleanupTarget> {
    target_when(profile, crate::labs::remote_dictation())
}

fn target_when(profile: &Profile, lab_on: bool) -> Option<CleanupTarget> {
    if !lab_on || !profile.cleanup.enabled {
        return None;
    }
    let dashscope = dashscope_cleanup_selected();
    Some(CleanupTarget {
        model: Model {
            provider: if dashscope {
                DASHSCOPE_SLOT.to_owned()
            } else {
                OPENROUTER_SLOT.to_owned()
            },
            id: cleanup_model_id(profile.cleanup.model.trim(), dashscope),
            variant: None,
        },
        thinking: profile.cleanup.thinking,
    })
}

fn dashscope_cleanup_selected() -> bool {
    let (_, remote) = crate::app_settings::runtime();
    remote.backend == crate::app_settings::RemoteTranscriptionBackend::Custom
        && (remote.custom.provider_id == DASHSCOPE_SLOT
            || remote.custom.protocol == crate::app_settings::CustomProtocol::DashscopeAsr)
}

fn cleanup_model_id(model: &str, dashscope: bool) -> String {
    if !dashscope {
        return model.to_owned();
    }
    if model.is_empty() {
        return DASHSCOPE_CLEANUP_MODEL.to_owned();
    }
    model
        .rsplit_once('/')
        .map(|(_, id)| id)
        .unwrap_or(model)
        .to_owned()
}

/// Runs one cleanup or rewrite through `target` and returns the model's text.
pub(super) fn generate(
    prompt: &str,
    target: &CleanupTarget,
    deadline: Duration,
    cancelled: &AtomicBool,
) -> Result<Generated> {
    if cancelled.load(Ordering::Acquire) {
        return Err(eyre!("Cleanup was cancelled"));
    }
    let dashscope = target.model.provider == DASHSCOPE_SLOT;
    let model = target.model.id.trim();
    if model.is_empty() {
        return Err(eyre!(if dashscope {
            "Cleanup model is not set for this mode. Enter a Bailian model ID such as qwen3.8-flash."
        } else {
            "Cleanup model is not set for this mode. Enter an OpenRouter model ID such as qwen/qwen3.8-flash."
        }));
    }
    let slot = if dashscope {
        DASHSCOPE_SLOT
    } else {
        OPENROUTER_SLOT
    };
    let endpoint = if dashscope {
        let (_, remote) = crate::app_settings::runtime();
        crate::transcription::remote::dashscope::chat_completions_url(&remote.custom.base_url)
    } else {
        format!("{OPENROUTER_BASE_URL}/chat/completions")
    };
    let secrets = crate::transcription::remote::secrets::shared_secrets()
        .map_err(|error| eyre!("Could not read the saved provider keys: {error}"))?;
    let api_key = secrets.for_provider(slot).api_key;
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(eyre!(if dashscope {
            "No Bailian API key is saved. Add one under Labs › Remote dictation."
        } else {
            "No OpenRouter API key is saved. Add one under Labs › Remote dictation."
        }));
    }
    request_chat(
        &endpoint,
        api_key,
        model,
        prompt,
        target.thinking,
        deadline,
        cancelled,
        dashscope,
    )
    .map(|text| Generated {
        text,
        model: Some(target.model.clone()),
    })
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    session_id: &'a str,
    messages: [ChatMessage<'a>; 1],
    stream: bool,
    temperature: f32,
    reasoning: ReasoningControl,
}

/// OpenRouter's unified switch for a model's thinking/reasoning mode. Sent
/// explicitly so a reasoning model does not think by default during cleanup.
#[derive(Serialize)]
struct ReasoningControl {
    enabled: bool,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'static str,
    content: Vec<ChatContentPart<'a>>,
}

#[derive(Serialize)]
struct ChatContentPart<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<CacheControl>,
}

#[derive(Serialize)]
struct CacheControl {
    #[serde(rename = "type")]
    kind: &'static str,
}

/// Cache accounting returned in an OpenRouter chat completion's `usage` object.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct CacheUsage {
    prompt_tokens: u64,
    cached_tokens: u64,
    cache_write_tokens: u64,
}

#[derive(Debug)]
struct ChatCompletion {
    text: String,
    usage: Option<CacheUsage>,
}

/// Sends one non-streaming chat-completions request and returns only the
/// assistant text. Outbound HTTPS goes through `crate::net`; plain HTTP is
/// accepted only on this computer for local servers and tests.
fn request_chat(
    endpoint: &str,
    api_key: &str,
    model: &str,
    prompt: &str,
    thinking: bool,
    deadline: Duration,
    cancelled: &AtomicBool,
    dashscope: bool,
) -> Result<String> {
    if cancelled.load(Ordering::Acquire) {
        return Err(eyre!("Cleanup was cancelled"));
    }
    if deadline.is_zero() {
        return Err(eyre!("Cleanup exceeded its deadline"));
    }
    let (content, cache_key) = chat_content(prompt);
    let session_id = prompt_session_id(model, cache_key);
    let body = if dashscope {
        serde_json::to_vec(&serde_json::json!({
            "model": model,
            "messages": [{
                "role": "user",
                "content": prompt,
            }],
            "stream": false,
            "temperature": 0.0,
            "enable_thinking": thinking,
        }))?
    } else {
        let request = ChatRequest {
            model,
            session_id: &session_id,
            messages: [ChatMessage {
                role: "user",
                content,
            }],
            stream: false,
            temperature: 0.0,
            reasoning: ReasoningControl { enabled: thinking },
        };
        serde_json::to_vec(&request)?
    };
    let configure = move |config: crate::net::Config| {
        config
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(deadline))
    };
    let agent = if endpoint.starts_with("https://") {
        crate::net::agent(endpoint, |config| configure(config).https_only(true))
    } else {
        crate::net::loopback_agent(configure)
    };
    let authorization = format!("Bearer {}", api_key.trim());
    let request = agent
        .post(endpoint)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", &format!("hex/{}", crate::VERSION))
        .header("Authorization", &authorization);
    let request = if dashscope {
        request
    } else {
        request.header("X-OpenRouter-Cache", "true")
    };
    let response = request.send(&body);
    let mut response = response.map_err(|error| {
        eyre!(
            "Cleanup request failed: {}",
            crate::net::unreachable(endpoint, &error)
        )
    })?;
    if cancelled.load(Ordering::Acquire) {
        return Err(eyre!("Cleanup was cancelled"));
    }
    let status = response.status().as_u16();
    let response_cache = response
        .headers()
        .get("x-openrouter-cache-status")
        .and_then(|value| value.to_str().ok())
        .map(str::to_ascii_uppercase);
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE as u64)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => {
                eyre!("Cleanup provider sent a response that is too large")
            }
            error => eyre!(
                "Cleanup request failed: {}",
                crate::net::unreachable(endpoint, &error)
            ),
        })?;
    if !(200..300).contains(&status) {
        return Err(eyre!(
            "Cleanup provider answered HTTP {status}: {}",
            provider_error(&bytes, api_key)
        ));
    }
    let completion = parse_completion(&bytes, api_key)?;
    log_cache_usage(model, response_cache.as_deref(), completion.usage.as_ref());
    Ok(completion.text)
}

/// Splits the cleanup prompt into cacheable and per-dictation text blocks.
/// Concatenating the returned blocks reproduces `prompt` byte for byte. When
/// the expected context boundary is absent, the whole prompt stays uncached.
fn chat_content(prompt: &str) -> (Vec<ChatContentPart<'_>>, &str) {
    if let Some(boundary) = prompt.find(PROMPT_CACHE_BOUNDARY) {
        let (stable, dynamic) = prompt.split_at(boundary);
        if !stable.is_empty() && !dynamic.is_empty() {
            return (
                vec![
                    ChatContentPart {
                        kind: "text",
                        text: stable,
                        cache_control: Some(CacheControl { kind: "ephemeral" }),
                    },
                    ChatContentPart {
                        kind: "text",
                        text: dynamic,
                        cache_control: None,
                    },
                ],
                stable,
            );
        }
    }
    (
        vec![ChatContentPart {
            kind: "text",
            text: prompt,
            cache_control: None,
        }],
        prompt,
    )
}

/// A stable, privacy-safe sticky-routing key for one model and reusable
/// cleanup prefix. Keeping the key stable across different transcripts lets
/// OpenRouter keep those requests on the provider holding the warm prefix.
fn prompt_session_id(model: &str, cache_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(model.trim().as_bytes());
    hasher.update([0]);
    hasher.update(cache_key.as_bytes());
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{SESSION_ID_PREFIX}{}", &digest[..24])
}

fn log_cache_usage(model: &str, response_cache: Option<&str>, usage: Option<&CacheUsage>) {
    let response_cache = response_cache.unwrap_or("untracked");
    match usage {
        Some(usage) => tracing::info!(
            model,
            response_cache,
            prompt_tokens = usage.prompt_tokens,
            cached_prompt_tokens = usage.cached_tokens,
            cache_write_tokens = usage.cache_write_tokens,
            "cleanup cache usage"
        ),
        None => tracing::info!(model, response_cache, "cleanup cache usage"),
    }
}

/// The assistant text from a Chat Completions reply: `choices[0].message.content`
/// as a string or as an array of text parts. Errors never echo the API key.
fn parse_completion(body: &[u8], api_key: &str) -> Result<ChatCompletion> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| eyre!("Cleanup provider returned a response that is not JSON"))?;
    if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
        let detail = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .map(|detail| sanitize(detail, api_key))
            .unwrap_or_else(|| "the provider reported an error".to_owned());
        return Err(eyre!("Cleanup provider returned an error: {detail}"));
    }
    let content = value.pointer("/choices/0/message/content");
    let text = match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        let reason = value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            .unwrap_or("empty");
        return Err(eyre!(
            "Cleanup provider returned no text (finish reason: {reason})"
        ));
    }
    let usage = value
        .get("usage")
        .filter(|usage| usage.is_object())
        .map(|usage| CacheUsage {
            prompt_tokens: usage
                .get("prompt_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            cached_tokens: usage
                .pointer("/prompt_tokens_details/cached_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            cache_write_tokens: usage
                .pointer("/prompt_tokens_details/cache_write_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        });
    Ok(ChatCompletion {
        text: trimmed.to_owned(),
        usage,
    })
}

/// A short, single-line message from a provider error body, with any copy of
/// the API key redacted. The raw body is never echoed when no message field
/// exists.
fn provider_error(body: &[u8], api_key: &str) -> String {
    let detail = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| value.get("error").and_then(Value::as_str))
                .or_else(|| value.get("message").and_then(Value::as_str))
                .map(str::to_owned)
        });
    match detail {
        Some(detail) => sanitize(&detail, api_key),
        None => "the provider gave no error details".to_owned(),
    }
}

fn sanitize(raw: &str, api_key: &str) -> String {
    let redacted = if api_key.is_empty() {
        raw.to_owned()
    } else {
        raw.replace(api_key, "[redacted]")
    };
    let single: String = redacted
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let trimmed = single.trim();
    let mut short: String = trimmed.chars().take(300).collect();
    if trimmed.chars().count() > 300 {
        short.push('…');
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};
    use std::time::Instant;

    fn request_json(request: &str) -> Value {
        let (_, body) = request
            .split_once("\r\n\r\n")
            .expect("captured request has a header/body boundary");
        serde_json::from_str(body).expect("captured cleanup request body is JSON")
    }

    fn mock_server(
        status: &'static str,
        body: &'static str,
        delay: Duration,
    ) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut headers = String::new();
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("content-length:") {
                    length = line
                        .split(':')
                        .nth(1)
                        .and_then(|value| value.trim().parse().ok())
                        .unwrap_or(0);
                }
                headers.push_str(&line);
            }
            let mut request_body = vec![0u8; length];
            reader.read_exact(&mut request_body).unwrap();
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            format!(
                "{request_line}{headers}\r\n{}",
                String::from_utf8_lossy(&request_body)
            )
        });
        (format!("http://{address}/api/v1/chat/completions"), handle)
    }

    #[test]
    fn a_mode_without_the_lab_or_the_switch_stays_on_opencode() {
        let mut profile = Profile::new("Test", "");
        assert!(target_when(&profile, true).is_none());
        profile.cleanup.enabled = true;
        assert!(target_when(&profile, false).is_none());
        let target = target_when(&profile, true).unwrap();
        assert_eq!(target.model().provider, OPENROUTER_SLOT);
        profile.cleanup.model = " qwen/qwen3.8-flash ".into();
        let target = target_when(&profile, true).unwrap();
        assert_eq!(target.model().id, "qwen/qwen3.8-flash");
    }

    #[test]
    fn completion_accepts_text_and_text_parts_and_refuses_empty() {
        let body = br#"{"choices":[{"message":{"content":"  Cleaned text.  "}}]}"#;
        assert_eq!(
            parse_completion(body, "sk-secret").unwrap().text,
            "Cleaned text."
        );
        let parts = br#"{"choices":[{"message":{"content":[{"type":"text","text":"A"},{"type":"text","text":"B"}]}}]}"#;
        assert_eq!(parse_completion(parts, "sk-secret").unwrap().text, "AB");
        let empty = br#"{"choices":[{"message":{"content":""},"finish_reason":"stop"}]}"#;
        let error = parse_completion(empty, "sk-secret")
            .unwrap_err()
            .to_string();
        assert!(error.contains("no text"), "{error}");
    }

    #[test]
    fn completion_reports_provider_cache_usage() {
        let body = br#"{"choices":[{"message":{"content":"Cached."}}],"usage":{"prompt_tokens":10339,"prompt_tokens_details":{"cached_tokens":10318,"cache_write_tokens":17}}}"#;
        let completion = parse_completion(body, "sk-secret").unwrap();
        assert_eq!(
            completion.usage,
            Some(CacheUsage {
                prompt_tokens: 10339,
                cached_tokens: 10318,
                cache_write_tokens: 17,
            })
        );
        let no_usage = br#"{"choices":[{"message":{"content":"No usage."}}]}"#;
        assert_eq!(parse_completion(no_usage, "sk-secret").unwrap().usage, None);
    }

    #[test]
    fn provider_errors_are_short_and_redact_the_key() {
        let body = br#"{"error":{"message":"invalid key sk-secret-123\r\nfor this model"}}"#;
        let detail = provider_error(body, "sk-secret-123");
        assert!(detail.contains("[redacted]"), "{detail}");
        assert!(!detail.contains("sk-secret-123"));
        assert!(!detail.contains('\n'));
        assert_eq!(
            provider_error(b"<html>secret page</html>", "sk"),
            "the provider gave no error details"
        );
    }

    #[test]
    fn a_successful_chat_completion_sends_bearer_and_returns_text() {
        let (endpoint, server) = mock_server(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Hello from Qwen."}}]}"#,
            Duration::ZERO,
        );
        let text = request_chat(
            &endpoint,
            "sk-test-secret",
            "qwen/qwen3.8-flash",
            "Rewrite this.",
            false,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            false,
        )
        .unwrap();
        assert_eq!(text, "Hello from Qwen.");
        let request = server.join().unwrap();
        let lower = request.to_ascii_lowercase();
        assert!(
            request.starts_with("POST /api/v1/chat/completions "),
            "{request}"
        );
        assert!(
            lower.contains("authorization: bearer sk-test-secret"),
            "{request}"
        );
        assert!(
            request.contains(r#""model":"qwen/qwen3.8-flash""#),
            "{request}"
        );
        assert!(lower.contains("x-openrouter-cache: true"), "{request}");
        let body = request_json(&request);
        let session_id = body["session_id"].as_str().unwrap();
        assert!(session_id.starts_with(SESSION_ID_PREFIX), "{session_id}");
        assert!(session_id.len() <= 256, "{session_id}");
        assert_eq!(
            body["messages"][0]["content"],
            serde_json::json!([{"type":"text","text":"Rewrite this."}])
        );
        assert!(!request.contains("cache_control"), "{request}");
        assert!(request.contains(r#""stream":false"#), "{request}");
        assert!(request.contains(r#""temperature":0.0"#), "{request}");
        assert!(
            request.contains(r#""reasoning":{"enabled":false}"#),
            "{request}"
        );
    }

    #[test]
    fn prompt_cache_marks_only_the_stable_prefix_and_preserves_text() {
        let stable = "Protocol text.\n\nProfile instructions:\nKeep the speaker's spelling.\n\nVocabulary (spell these exactly): Rune";
        let dynamic = "\n\nForeground application: Slack\nBrowser host: none\n\nRaw transcript:\n<transcript>\nclean this up\n</transcript>";
        let prompt = format!("{stable}{dynamic}");
        let (endpoint, server) = mock_server(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Cleaned prompt."}}]}"#,
            Duration::ZERO,
        );
        let text = request_chat(
            &endpoint,
            "sk-test-secret",
            "tencent/hy4.1-flash",
            &prompt,
            false,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            false,
        )
        .unwrap();
        assert_eq!(text, "Cleaned prompt.");

        let request = server.join().unwrap();
        let body = request_json(&request);
        let content = body["messages"][0]["content"]
            .as_array()
            .expect("cleanup prompt uses content parts");
        assert_eq!(content.len(), 2, "{body}");
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], stable);
        assert_eq!(
            content[0]["cache_control"],
            serde_json::json!({"type":"ephemeral"})
        );
        assert_eq!(content[1]["type"], "text");
        assert_eq!(content[1]["text"], dynamic);
        assert!(content[1].get("cache_control").is_none(), "{body}");
        let joined = format!(
            "{}{}",
            content[0]["text"].as_str().unwrap(),
            content[1]["text"].as_str().unwrap()
        );
        assert_eq!(joined, prompt);
        assert_eq!(
            body["session_id"].as_str().unwrap(),
            prompt_session_id("tencent/hy4.1-flash", stable)
        );
        assert!(!body["session_id"].as_str().unwrap().contains("Slack"));
    }

    #[test]
    fn dynamic_context_reuses_the_same_sticky_cache_session() {
        let stable = "Protocol.\n\nProfile instructions:\nUse punctuation.\n\nVocabulary: Rune";
        let first = format!(
            "{stable}\n\nForeground application: Slack\nBrowser host: none\n\nRaw transcript:\nfirst sentence"
        );
        let second = format!(
            "{stable}\n\nForeground application: Brave\nBrowser host: example.com\n\nRaw transcript:\nsecond sentence"
        );
        let (first_parts, first_key) = chat_content(&first);
        let (second_parts, second_key) = chat_content(&second);
        assert_eq!(first_key, stable);
        assert_eq!(second_key, stable);
        assert_eq!(first_parts.len(), 2);
        assert_eq!(second_parts.len(), 2);
        assert_eq!(first_parts[0].text, stable);
        assert_eq!(second_parts[0].text, stable);
        assert_eq!(
            prompt_session_id("tencent/hy4.1-flash", first_key),
            prompt_session_id("tencent/hy4.1-flash", second_key)
        );
        assert_ne!(
            prompt_session_id("tencent/hy4.1-flash", first_key),
            prompt_session_id("qwen/qwen3.8-flash", second_key)
        );
        let changed = format!(
            "Protocol.\n\nProfile instructions:\nUse British spelling.{PROMPT_CACHE_BOUNDARY}Slack"
        );
        let (_, changed_key) = chat_content(&changed);
        assert_ne!(
            prompt_session_id("tencent/hy4.1-flash", first_key),
            prompt_session_id("tencent/hy4.1-flash", changed_key)
        );
    }

    #[test]
    fn thinking_can_be_enabled_for_a_direct_cleanup_model() {
        let (endpoint, server) = mock_server(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Thinking cleaned text."}}]}"#,
            Duration::ZERO,
        );
        let text = request_chat(
            &endpoint,
            "sk-test-secret",
            "tencent/hy4.1-flash",
            "Rewrite this.",
            true,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            false,
        )
        .unwrap();
        assert_eq!(text, "Thinking cleaned text.");
        let request = server.join().unwrap();
        assert!(
            request.contains(r#""reasoning":{"enabled":true}"#),
            "{request}"
        );
    }

    #[test]
    fn an_error_status_is_reported_without_leaking_the_key() {
        let (endpoint, server) = mock_server(
            "401 Unauthorized",
            r#"{"error":{"message":"No auth credentials found"}}"#,
            Duration::ZERO,
        );
        let error = request_chat(
            &endpoint,
            "sk-test-secret",
            "qwen/qwen3.8-flash",
            "Rewrite this.",
            false,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            false,
        )
        .unwrap_err()
        .to_string();
        server.join().unwrap();
        assert!(error.contains("HTTP 401"), "{error}");
        assert!(error.contains("No auth credentials found"), "{error}");
        assert!(!error.contains("sk-test-secret"), "{error}");
    }

    #[test]
    fn an_error_inside_a_successful_reply_also_redacts_the_key() {
        let body = br#"{"error":{"message":"model rejected sk-test-secret"}}"#;
        let error = parse_completion(body, "sk-test-secret")
            .unwrap_err()
            .to_string();
        assert!(error.contains("[redacted]"), "{error}");
        assert!(!error.contains("sk-test-secret"), "{error}");
    }

    #[test]
    fn a_cancelled_or_past_deadline_request_stops_before_sending() {
        let cancelled = AtomicBool::new(true);
        let error = request_chat(
            "http://127.0.0.1:9/never",
            "sk",
            "model",
            "prompt",
            false,
            Duration::from_secs(5),
            &cancelled,
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("cancelled"), "{error}");
        let error = request_chat(
            "http://127.0.0.1:9/never",
            "sk",
            "model",
            "prompt",
            false,
            Duration::ZERO,
            &AtomicBool::new(false),
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("deadline"), "{error}");
    }

    #[test]
    fn an_empty_cleanup_model_fails_before_any_key_is_read() {
        let mut profile = Profile::new("Mode", "");
        profile.cleanup.enabled = true;
        let target = target_when(&profile, true).unwrap();
        let error = generate(
            "Rewrite this.",
            &target,
            Duration::from_secs(5),
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("Cleanup model is not set"), "{error}");
    }

    #[test]
    fn a_slow_provider_is_cut_off_by_the_deadline() {
        let (endpoint, server) = mock_server(
            "200 OK",
            r#"{"choices":[{"message":{"content":"late"}}]}"#,
            Duration::from_millis(600),
        );
        let started = Instant::now();
        let error = request_chat(
            &endpoint,
            "sk-test-secret",
            "qwen/qwen3.8-flash",
            "Rewrite this.",
            false,
            Duration::from_millis(120),
            &AtomicBool::new(false),
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(error.contains("Cleanup request failed"), "{error}");
        let _ = server.join();
    }

    struct TempSupportDir {
        previous: Option<std::ffi::OsString>,
        path: std::path::PathBuf,
    }

    impl TempSupportDir {
        fn install() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("hex-byok-live-{}-{nonce}", std::process::id()));
            std::fs::create_dir(&path).unwrap();
            let previous = std::env::var_os("HEX_APPLICATION_SUPPORT_DIR");
            // This ignored live test runs alone; the guard restores the value
            // even if an assertion fails.
            unsafe { std::env::set_var("HEX_APPLICATION_SUPPORT_DIR", &path) };
            Self { previous, path }
        }
    }

    impl Drop for TempSupportDir {
        fn drop(&mut self) {
            unsafe {
                match &self.previous {
                    Some(value) => std::env::set_var("HEX_APPLICATION_SUPPORT_DIR", value),
                    None => std::env::remove_var("HEX_APPLICATION_SUPPORT_DIR"),
                }
            }
            let _ = std::fs::remove_file(self.path.join("remote-secrets.json"));
            let _ = std::fs::remove_dir(&self.path);
        }
    }

    #[test]
    #[ignore = "live OpenRouter smoke; set OPENROUTER_API_KEY"]
    fn live_openrouter_cleanup_qwen_3_8_flash() {
        let api_key = std::env::var("OPENROUTER_API_KEY")
            .expect("OPENROUTER_API_KEY must be set for the live smoke test");
        assert!(!api_key.trim().is_empty(), "OPENROUTER_API_KEY is empty");
        let _support = TempSupportDir::install();
        let key = api_key.trim().to_owned();
        crate::transcription::remote::secrets::update_shared_secrets(|secrets| {
            secrets.set_provider(OPENROUTER_SLOT, key, std::collections::BTreeMap::new());
        })
        .unwrap();

        let mut profile = Profile::new("Live cleanup", "");
        profile.cleanup.enabled = true;
        profile.cleanup.model = "qwen/qwen3.8-flash".into();
        let target = target_when(&profile, true).expect("BYOK cleanup target is configured");
        let generated = generate(
            "Rewrite this dictated sentence with correct punctuation and capitalization only, \
             and reply with the rewritten sentence only: ask argon to review the implementation",
            &target,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap_or_else(|error| panic!("live OpenRouter cleanup failed: {error}"));
        let lower = generated.text.to_ascii_lowercase();
        assert!(lower.contains("argon"), "unexpected cleanup text: {lower}");
        assert!(
            lower.contains("review") && lower.contains("implementation"),
            "unexpected cleanup text: {lower}"
        );
    }
}
