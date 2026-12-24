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

use super::{Generated, Model, Profile};

/// The OpenRouter API root for chat completions.
pub(super) const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
/// The `remote-secrets.json` provider slot holding the OpenRouter key. The
/// Remote dictation Custom API dialog writes the same slot for provider
/// `openrouter`, so one saved key serves both speech and cleanup.
pub(crate) const OPENROUTER_SLOT: &str = "openrouter";
/// OpenRouter chat responses are small; refuse anything over this.
const MAX_RESPONSE: usize = 1024 * 1024;

/// The model a mode's cleanup request names, for both the request body and
/// the processing observation.
#[derive(Clone, Debug)]
pub(super) struct CleanupTarget {
    model: Model,
}

/// One mode's direct cleanup choices, copied from its persisted post-processing
/// settings when the runtime profile is built.
#[derive(Clone, Default)]
pub(super) struct Cleanup {
    enabled: bool,
    model: String,
}

impl Cleanup {
    pub(super) fn from_settings(settings: &super::PostProcessingSettings) -> Self {
        Self {
            enabled: settings.cleanup_byok,
            model: settings.cleanup_model.clone(),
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
    Some(CleanupTarget {
        model: Model {
            provider: OPENROUTER_SLOT.to_owned(),
            id: profile.cleanup.model.trim().to_owned(),
            variant: None,
        },
    })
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
    let model = target.model.id.trim();
    if model.is_empty() {
        return Err(eyre!(
            "Cleanup model is not set for this mode. Enter an OpenRouter model ID such as qwen/qwen3.8-flash."
        ));
    }
    let endpoint = format!("{OPENROUTER_BASE_URL}/chat/completions");
    let secrets = crate::transcription::remote::secrets::shared_secrets()
        .map_err(|error| eyre!("Could not read the saved provider keys: {error}"))?;
    let api_key = secrets.for_provider(OPENROUTER_SLOT).api_key;
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(eyre!(
            "No OpenRouter API key is saved. Add one under Labs › Remote dictation."
        ));
    }
    request_chat(&endpoint, api_key, model, prompt, deadline, cancelled).map(|text| Generated {
        text,
        model: Some(target.model.clone()),
    })
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: [ChatMessage<'a>; 1],
    stream: bool,
    temperature: f32,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'static str,
    content: &'a str,
}

/// Sends one non-streaming chat-completions request and returns only the
/// assistant text. Outbound HTTPS goes through `crate::net`; plain HTTP is
/// accepted only on this computer for local servers and tests.
fn request_chat(
    endpoint: &str,
    api_key: &str,
    model: &str,
    prompt: &str,
    deadline: Duration,
    cancelled: &AtomicBool,
) -> Result<String> {
    if cancelled.load(Ordering::Acquire) {
        return Err(eyre!("Cleanup was cancelled"));
    }
    if deadline.is_zero() {
        return Err(eyre!("Cleanup exceeded its deadline"));
    }
    let request = ChatRequest {
        model,
        messages: [ChatMessage {
            role: "user",
            content: prompt,
        }],
        stream: false,
        temperature: 0.0,
    };
    let body = serde_json::to_vec(&request)?;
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
    let response = agent
        .post(endpoint)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", &format!("hex/{}", crate::VERSION))
        .header("Authorization", &authorization)
        .send(&body);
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
    parse_completion(&bytes, api_key)
}

/// The assistant text from a Chat Completions reply: `choices[0].message.content`
/// as a string or as an array of text parts. Errors never echo the API key.
fn parse_completion(body: &[u8], api_key: &str) -> Result<String> {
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
    Ok(trimmed.to_owned())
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
            parse_completion(body, "sk-secret").unwrap(),
            "Cleaned text."
        );
        let parts = br#"{"choices":[{"message":{"content":[{"type":"text","text":"A"},{"type":"text","text":"B"}]}}]}"#;
        assert_eq!(parse_completion(parts, "sk-secret").unwrap(), "AB");
        let empty = br#"{"choices":[{"message":{"content":""},"finish_reason":"stop"}]}"#;
        let error = parse_completion(empty, "sk-secret")
            .unwrap_err()
            .to_string();
        assert!(error.contains("no text"), "{error}");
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
            Duration::from_secs(5),
            &AtomicBool::new(false),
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
        assert!(
            request.contains(r#""content":"Rewrite this.""#),
            "{request}"
        );
        assert!(request.contains(r#""stream":false"#), "{request}");
        assert!(request.contains(r#""temperature":0.0"#), "{request}");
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
            Duration::from_secs(5),
            &AtomicBool::new(false),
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
            Duration::from_secs(5),
            &cancelled,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("cancelled"), "{error}");
        let error = request_chat(
            "http://127.0.0.1:9/never",
            "sk",
            "model",
            "prompt",
            Duration::ZERO,
            &AtomicBool::new(false),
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
            Duration::from_millis(120),
            &AtomicBool::new(false),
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
