# Bring-your-own-key cleanup

Hex can send a mode's rewrite directly to OpenRouter or Bailian with the
owner's key, without a running OpenCode service. The feature is behind
**Labs › Remote dictation**, which is off by default.

A managed policy that locks OpenCode processing does not block this direct
OpenRouter path while **Labs › Remote dictation** is on. In that case **Modes**
offers OpenRouter only, hides the OpenCode model rows, and enabling
**Processing** selects OpenRouter. A managed Labs lock still turns the lab and
this path off.

## Setup

1. Turn on **Labs › Remote dictation**.
2. Open **General › Remote dictation**, choose the **Custom API** tab, and pick
   the **OpenRouter** provider.
3. Paste the OpenRouter API key into **API key**. The key is saved only in the
   owner-only `remote-secrets.json` file beside Hex's support files, under the
   `openrouter` provider slot. It is never written to `settings.json`, CLI or
   control output, history, or diagnostic logs.
4. In **Modes**, select a mode, turn on **Processing**, and set **Cleanup
   provider** to **OpenRouter**.
5. Enter the cleanup model under **Cleanup model**. For Qwen 3.8 Flash, use
   `qwen/qwen3.8-flash`.
6. Leave **Thinking** off for the fastest cleanup, or choose **On** when a
   model needs reasoning before rewriting. Off is saved as the default.

The same saved OpenRouter key also serves cloud speech-to-text. Select
`microsoft/mai-transcribe-2.5` under the Custom API tab to use OpenRouter for
dictation; see [`remote-dictation.md`](remote-dictation.md).

For Bailian / DashScope China, pick that provider and paste the Bailian key.
Cleanup then posts to the matching China chat endpoint with the same key,
default model `qwen3.8-flash`, and `enable_thinking` matching the mode's
Thinking switch. The default host is
`https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions`. A
workspace API Host in the Custom API base URL is used for cleanup as well as
speech.

## Request and failure behavior

Cleanup sends one non-streaming `POST` to
`https://openrouter.ai/api/v1/chat/completions` through Hex's `src/net`
client. The JSON body names the configured OpenRouter model, puts Hex's
rewrite instruction in a user message, sets `stream` to `false`, uses
`temperature` `0.0`, and sends an explicit `reasoning.enabled` choice. The
provider key is sent as a bearer token.

### Prompt and response caching

The user message is split into two text blocks without changing the combined
prompt text:

1. The stable prefix — the protocol rules, the mode's profile instructions, and
   vocabulary — carries `cache_control: {"type": "ephemeral"}`.
2. From `Foreground application:` onward — app, browser host, caret context,
   and the current transcript — is sent as a separate block with no cache
   marker.

Each request also sends a stable top-level `session_id` derived from the model
and stable prefix. OpenRouter uses that key to keep related requests on the
same provider so the provider's prompt cache can stay warm. The request also
includes `X-OpenRouter-Cache: true`, enabling OpenRouter's separate exact-match
response cache: an identical follow-up request can return immediately at no
billing.

The completion's `usage.prompt_tokens_details.cached_tokens` and
`cache_write_tokens`, plus the `X-OpenRouter-Cache-Status` response header, are
logged with the `cleanup cache usage` message. Provider prompt-cache support,
minimum prompt length, and TTL depend on the selected model and route. Hex
does not persist transcripts or cleaned text in a local cache.

When the lab or a mode's OpenRouter choice is off, Hex keeps the existing
OpenCode rewrite unchanged. When OpenRouter is chosen, a missing model or key,
an HTTP error, an empty completion, a timeout, or cancellation records the
reason on the processing observation and pastes the corrected transcript
instead. Errors redact the key and are capped to a short single-line message.

The mode's persisted choices live under its existing post-processing settings:
`cleanup_byok`, `cleanup_model`, and `cleanup_thinking`, all omitted from JSON
when left at their defaults. A mode using OpenRouter no longer needs OpenCode
processing to be available, but a managed policy that turns the Remote
dictation Lab off still closes the feature.
