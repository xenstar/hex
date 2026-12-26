//! Alibaba Bailian / DashScope China Qwen ASR over the duplex WebSocket.
//!
//! One Bailian API key is enough: Hex opens
//! `wss://dashscope.aliyuncs.com/api-ws/v1/inference`, sends `run-task`,
//! streams 16 kHz PCM, then `finish-task`. Dictionary hotwords travel as
//! the streaming `vocabulary` map and a short context string.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::Message;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;

use super::custom::CustomCall;
use super::secrets::CustomSecrets;

pub(crate) const DASHSCOPE_SLOT: &str = "dashscope";
pub(crate) const DEFAULT_HTTP_BASE: &str = "https://dashscope.aliyuncs.com";
pub(crate) const DEFAULT_ASR_MODEL: &str = "qwen-audio-3.1-asr-flash-streaming";
pub(crate) const DEFAULT_CLEANUP_MODEL: &str = "qwen3.8-flash";
const CHINA_MAAS_SUFFIX: &str = ".cn-beijing.maas.aliyuncs.com";

const READY_TIMEOUT: Duration = Duration::from_secs(8);
const FINISH_TIMEOUT: Duration = Duration::from_secs(30);
const PCM_CHUNK: usize = 3200 * 2; // 100 ms of 16-bit mono at 16 kHz

pub(super) fn transcribe(
    call: &CustomCall,
    secrets: &CustomSecrets,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("remote transcription was cancelled".into());
    }
    let api_key = secrets.api_key.trim();
    if api_key.is_empty() {
        return Err("No Bailian API key is saved. Add one under Remote dictation.".into());
    }
    let model = call.model_id.trim();
    if model.is_empty() {
        return Err("choose a Qwen speech model before dictating".into());
    }
    let pcm = wav_to_pcm16(&call.wav)?;
    let url = inference_url(&normalize_http_base(&call.base_url))?;
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|error| format!("Bailian WebSocket URL is invalid: {error}"))?;
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {api_key}"))
            .map_err(|_| "Bailian API key is not a valid header value".to_string())?,
    );
    let (mut socket, _) = tungstenite::connect(request)
        .map_err(|error| format!("could not open the Bailian WebSocket: {error}"))?;
    set_read_timeout(&mut socket, Duration::from_millis(250));

    let task_id = uuid_v4()?;
    let run = run_task_payload(
        &task_id,
        model,
        call.language.as_deref(),
        call.hotwords.as_deref(),
    );
    socket
        .send(Message::Text(run.to_string().into()))
        .map_err(|error| format!("could not start the Bailian task: {error}"))?;
    wait_for_event(&mut socket, cancel, READY_TIMEOUT, "task-started")?;

    for chunk in pcm.chunks(PCM_CHUNK) {
        if cancel.load(Ordering::Acquire) {
            return Err("remote transcription was cancelled".into());
        }
        socket
            .send(Message::Binary(chunk.to_vec().into()))
            .map_err(|error| format!("could not send audio to Bailian: {error}"))?;
    }
    let finish = json!({
        "header": {
            "action": "finish-task",
            "task_id": task_id,
            "streaming": "duplex"
        },
        "payload": { "input": {} }
    });
    socket
        .send(Message::Text(finish.to_string().into()))
        .map_err(|error| format!("could not finish the Bailian task: {error}"))?;

    let text = collect_transcript(&mut socket, cancel, FINISH_TIMEOUT, model)?;
    let _ = socket.close(None);
    if text.trim().is_empty() {
        return Err("Bailian returned no text".into());
    }
    Ok(text)
}

/// Accept a shared China host, a workspace ID, or an API Host and return the
/// https origin Hex stores. Empty stays empty so callers can keep the default.
pub(crate) fn normalize_http_base(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    let lowered = trimmed.to_ascii_lowercase();
    let candidate = if let Some(rest) = lowered.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = lowered.strip_prefix("ws://") {
        format!("http://{rest}")
    } else if lowered.starts_with("https://") || lowered.starts_with("http://") {
        trimmed.to_owned()
    } else if is_workspace_id(trimmed) {
        format!("https://{trimmed}{CHINA_MAAS_SUFFIX}")
    } else if trimmed.contains('.') && !trimmed.contains('/') && !trimmed.contains(' ') {
        format!("https://{trimmed}")
    } else {
        trimmed.to_owned()
    };
    origin_only(&candidate).unwrap_or(candidate)
}

pub(crate) fn chat_completions_url(base_url: &str) -> String {
    let base = normalize_http_base(base_url);
    let base = if base.is_empty() {
        DEFAULT_HTTP_BASE.to_owned()
    } else {
        base
    };
    format!(
        "{}/compatible-mode/v1/chat/completions",
        base.trim_end_matches('/')
    )
}

pub(super) fn inference_url(base_url: &str) -> Result<String, String> {
    let trimmed = normalize_http_base(base_url);
    let trimmed = if trimmed.is_empty() {
        DEFAULT_HTTP_BASE.to_owned()
    } else {
        trimmed
    };
    let (scheme, rest) = if let Some(rest) = trimmed.strip_prefix("https://") {
        ("wss", rest)
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        ("ws", rest)
    } else {
        return Err("Bailian base URL must use http:// or https://".into());
    };
    Ok(format!("{scheme}://{rest}/api-ws/v1/inference"))
}

fn is_workspace_id(value: &str) -> bool {
    let lowered = value.to_ascii_lowercase();
    (lowered.starts_with("llm-") || lowered.starts_with("ws-"))
        && lowered.len() >= 8
        && lowered
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

fn origin_only(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let mut origin = format!("{}://{host}", parsed.scheme());
    if let Some(port) = parsed.port() {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    Some(origin)
}

pub(super) fn run_task_payload(
    task_id: &str,
    model: &str,
    language: Option<&str>,
    hotwords: Option<&str>,
) -> Value {
    let message = model.contains("message");
    let mut parameters = json!({
        "sample_rate": 16000,
        "format": "pcm",
    });
    if message {
        parameters["disfluency_removal_enabled"] = json!(true);
        parameters["intermediate_result_enabled"] = json!(true);
    } else {
        parameters["semantic_punctuation_enabled"] = json!(false);
        parameters["speech_noise_threshold"] = json!(0.4);
    }
    if let Some(hint) = language.and_then(super::openrouter_asr::language_hint) {
        parameters["language_hints"] = json!([hint]);
    }
    if let Some(vocabulary) = vocabulary_map(hotwords) {
        parameters["vocabulary"] = vocabulary;
    }
    let mut input = json!({});
    if let Some(context) = vocabulary_context(hotwords) {
        input["context"] = json!([{
            "role": "user",
            "content": [{ "type": "input_text", "text": context }]
        }]);
    }
    json!({
        "header": {
            "action": "run-task",
            "task_id": task_id,
            "streaming": "duplex"
        },
        "payload": {
            "task_group": "audio",
            "task": "asr",
            "function": "recognition",
            "model": model,
            "parameters": parameters,
            "input": input
        }
    })
}

fn vocabulary_terms(hotwords: Option<&str>) -> Vec<String> {
    let Some(hotwords) = hotwords else {
        return Vec::new();
    };
    let mut terms = Vec::new();
    for raw in hotwords.split(['\n', ',']) {
        let term = raw.trim();
        if term.is_empty() {
            continue;
        }
        if terms
            .iter()
            .any(|kept: &String| kept.eq_ignore_ascii_case(term))
        {
            continue;
        }
        terms.push(term.to_owned());
        if terms.len() >= 100 {
            break;
        }
    }
    terms
}

fn vocabulary_map(hotwords: Option<&str>) -> Option<Value> {
    let terms = vocabulary_terms(hotwords);
    if terms.is_empty() {
        return None;
    }
    let mut map = BTreeMap::new();
    for term in terms {
        let weight = if term.contains(' ') || term.len() >= 8 {
            4
        } else {
            2
        };
        map.insert(term, weight);
    }
    Some(json!(map))
}

fn vocabulary_context(hotwords: Option<&str>) -> Option<String> {
    let terms = vocabulary_terms(hotwords);
    if terms.is_empty() {
        return None;
    }
    let prefix = "Domain vocabulary (preserve exact spellings when spoken): ";
    let mut body = terms.join(", ");
    if prefix.len() + body.len() > 400 {
        body = body
            .chars()
            .take(400usize.saturating_sub(prefix.len() + 1))
            .collect::<String>();
        if let Some(cut) = body.rfind(',') {
            body.truncate(cut);
        }
    }
    let out = format!("{prefix}{body}");
    (out.len() > prefix.len()).then_some(out)
}

fn wav_to_pcm16(wav: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader = hound::WavReader::new(Cursor::new(wav))
        .map_err(|error| format!("could not read the recorded WAV: {error}"))?;
    let spec = reader.spec();
    if spec.channels != 1 {
        return Err("Bailian dictation needs mono audio".into());
    }
    let mut pcm = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Int => {
            for sample in reader.samples::<i16>() {
                let sample = sample.map_err(|error| format!("invalid WAV sample: {error}"))?;
                pcm.extend_from_slice(&sample.to_le_bytes());
            }
        }
        hound::SampleFormat::Float => {
            for sample in reader.samples::<f32>() {
                let sample = sample.map_err(|error| format!("invalid WAV sample: {error}"))?;
                let clipped = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
                pcm.extend_from_slice(&clipped.to_le_bytes());
            }
        }
    }
    if pcm.is_empty() {
        return Err("the recording is empty".into());
    }
    Ok(pcm)
}

fn wait_for_event<S: std::io::Read + std::io::Write>(
    socket: &mut tungstenite::WebSocket<S>,
    cancel: &AtomicBool,
    timeout: Duration,
    expected: &str,
) -> Result<(), String> {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if cancel.load(Ordering::Acquire) {
            return Err("remote transcription was cancelled".into());
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                let event = event_name(&text);
                if event.as_deref() == Some(expected) {
                    return Ok(());
                }
                if event.as_deref() == Some("task-failed") {
                    return Err(task_failed_message(&text));
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => {
                return Err("Bailian closed the WebSocket before the task started".into());
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(format!("Bailian WebSocket failed: {error}")),
        }
    }
    Err(format!("Bailian did not send {expected} in time"))
}

fn collect_transcript<S: std::io::Read + std::io::Write>(
    socket: &mut tungstenite::WebSocket<S>,
    cancel: &AtomicBool,
    timeout: Duration,
    model: &str,
) -> Result<String, String> {
    let started = Instant::now();
    let mut committed = String::new();
    let mut last_partial = String::new();
    let message = model.contains("message");
    let mut sentences: BTreeMap<String, String> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    while started.elapsed() < timeout {
        if cancel.load(Ordering::Acquire) {
            return Err("remote transcription was cancelled".into());
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                match event_name(&text).as_deref() {
                    Some("result-generated") => {
                        if let Some(sentence) = value.pointer("/payload/output/sentence") {
                            if sentence.get("heartbeat").and_then(Value::as_bool) == Some(true) {
                                continue;
                            }
                            let piece = sentence
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim();
                            if piece.is_empty() {
                                continue;
                            }
                            if message {
                                let id = sentence
                                    .get("sentence_id")
                                    .map(|id| id.to_string())
                                    .unwrap_or_else(|| format!("s{}", order.len() + 1));
                                if !sentences.contains_key(&id) {
                                    order.push(id.clone());
                                }
                                sentences.insert(id, piece.to_owned());
                            } else if sentence.get("sentence_end").and_then(Value::as_bool)
                                == Some(false)
                            {
                                last_partial = piece.to_owned();
                            } else {
                                committed = merge_transcript(&committed, piece);
                                last_partial.clear();
                            }
                        } else if let Some(full) = value
                            .pointer("/payload/output/text")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|text| !text.is_empty())
                        {
                            committed = full.to_owned();
                        }
                    }
                    Some("task-finished") => {
                        let text = if message {
                            order
                                .iter()
                                .filter_map(|id| sentences.get(id).cloned())
                                .collect::<Vec<_>>()
                                .join(" ")
                        } else if committed.is_empty() {
                            last_partial
                        } else {
                            committed
                        };
                        return Ok(text.split_whitespace().collect::<Vec<_>>().join(" "));
                    }
                    Some("task-failed") => return Err(task_failed_message(&text)),
                    _ => {}
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(format!("Bailian WebSocket failed: {error}")),
        }
    }
    let text = if committed.is_empty() {
        last_partial
    } else {
        committed
    };
    if text.trim().is_empty() {
        Err("Bailian closed before returning a transcript".into())
    } else {
        Ok(text)
    }
}

fn merge_transcript(committed: &str, incoming: &str) -> String {
    let left = committed.trim();
    let right = incoming.trim();
    if right.is_empty() {
        return left.to_owned();
    }
    if left.is_empty() || right.starts_with(left) {
        return right.to_owned();
    }
    if left.ends_with(right) {
        return left.to_owned();
    }
    format!("{left} {right}")
}

fn event_name(text: &str) -> Option<String> {
    serde_json::from_str::<Value>(text).ok().and_then(|value| {
        value
            .pointer("/header/event")
            .and_then(Value::as_str)
            .map(str::to_owned)
    })
}

fn task_failed_message(text: &str) -> String {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    value
        .pointer("/payload/error_message")
        .or_else(|| value.pointer("/payload/message"))
        .or_else(|| value.pointer("/header/error_message"))
        .and_then(Value::as_str)
        .unwrap_or("Bailian ASR task failed")
        .to_owned()
}

fn uuid_v4() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| format!("could not create a task id: {error}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    ))
}

fn set_read_timeout(
    socket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    timeout: Duration,
) {
    match socket.get_mut() {
        tungstenite::stream::MaybeTlsStream::Plain(stream) => {
            let _ = stream.set_read_timeout(Some(timeout));
        }
        tungstenite::stream::MaybeTlsStream::NativeTls(stream) => {
            let _ = stream.get_mut().set_read_timeout(Some(timeout));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn china_https_base_becomes_the_inference_websocket() {
        assert_eq!(
            inference_url("https://dashscope.aliyuncs.com").unwrap(),
            "wss://dashscope.aliyuncs.com/api-ws/v1/inference"
        );
        assert_eq!(
            inference_url("http://127.0.0.1:9").unwrap(),
            "ws://127.0.0.1:9/api-ws/v1/inference"
        );
        assert_eq!(
            inference_url("llm-exampleworkspace").unwrap(),
            "wss://llm-exampleworkspace.cn-beijing.maas.aliyuncs.com/api-ws/v1/inference"
        );
        assert_eq!(
            inference_url("https://llm-exampleworkspace.cn-beijing.maas.aliyuncs.com/compatible-mode/v1")
                .unwrap(),
            "wss://llm-exampleworkspace.cn-beijing.maas.aliyuncs.com/api-ws/v1/inference"
        );
        assert_eq!(
            chat_completions_url("llm-exampleworkspace"),
            "https://llm-exampleworkspace.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url(""),
            "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions"
        );
    }

    #[test]
    fn streaming_run_task_carries_language_and_hotwords() {
        let payload = run_task_payload(
            "task-1",
            DEFAULT_ASR_MODEL,
            Some("en-US"),
            Some("JEV\nDokploy"),
        );
        assert_eq!(payload["payload"]["model"], DEFAULT_ASR_MODEL);
        assert_eq!(payload["payload"]["parameters"]["language_hints"][0], "en");
        assert_eq!(payload["payload"]["parameters"]["vocabulary"]["JEV"], 2);
        assert_eq!(payload["payload"]["parameters"]["vocabulary"]["Dokploy"], 2);
        let context = payload["payload"]["input"]["context"][0]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(context.contains("JEV"));
        assert!(context.contains("Dokploy"));
    }

    #[test]
    fn message_model_asks_for_native_final_polishing() {
        let payload = run_task_payload("task-2", "qwen-audio-3.1-asr-flash-message", None, None);
        assert_eq!(
            payload["payload"]["parameters"]["disfluency_removal_enabled"],
            true
        );
        assert!(
            payload["payload"]["parameters"]
                .get("language_hints")
                .is_none()
        );
    }

    #[test]
    fn mock_websocket_round_trip_returns_the_finished_sentence() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            let Message::Text(run) = socket.read().unwrap() else {
                panic!("expected run-task");
            };
            let run: Value = serde_json::from_str(&run).unwrap();
            let task_id = run["header"]["task_id"].as_str().unwrap().to_owned();
            socket
                .send(Message::Text(
                    json!({"header":{"event":"task-started","task_id":task_id}})
                        .to_string()
                        .into(),
                ))
                .unwrap();
            loop {
                match socket.read().unwrap() {
                    Message::Binary(_) => {}
                    Message::Text(text) => {
                        let value: Value = serde_json::from_str(&text).unwrap();
                        if value["header"]["action"] == "finish-task" {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            socket
                .send(Message::Text(
                    json!({
                        "header":{"event":"result-generated","task_id":task_id},
                        "payload":{"output":{"sentence":{"text":"Send it to Dokploy.","sentence_end":true}}}
                    })
                    .to_string()
                    .into(),
                ))
                .unwrap();
            socket
                .send(Message::Text(
                    json!({"header":{"event":"task-finished","task_id":task_id}})
                        .to_string()
                        .into(),
                ))
                .unwrap();
        });

        let wav = silent_wav();
        let call = CustomCall {
            protocol: super::super::custom::CustomProtocol::DashscopeAsr,
            base_url: format!("http://127.0.0.1:{port}"),
            model_id: DEFAULT_ASR_MODEL.into(),
            variant: None,
            extra_body: String::new(),
            wav,
            image_mime: None,
            image_bytes: Vec::new(),
            hotwords_context: None,
            asr_prompt: None,
            hotwords: Some("JEV".into()),
            language: Some("en".into()),
            provider_id: DASHSCOPE_SLOT.into(),
            system_prompt: "",
            instruction: "",
        };
        let mut secrets = CustomSecrets::default();
        secrets.api_key = "sk-test".into();
        let text = transcribe(&call, &secrets, &AtomicBool::new(false)).unwrap();
        server.join().unwrap();
        assert_eq!(text, "Send it to Dokploy.");
    }

    fn silent_wav() -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
            for _ in 0..1600 {
                writer.write_sample(0i16).unwrap();
            }
            writer.finalize().unwrap();
        }
        cursor.into_inner()
    }
}
