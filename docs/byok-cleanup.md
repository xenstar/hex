# Bring-your-own-key cleanup

Hex can send a mode's rewrite directly to OpenRouter with the owner's key,
without a running OpenCode service. The feature is behind **Labs › Remote
dictation**, which is off by default.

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

The same saved OpenRouter key also serves cloud speech-to-text. Select
`microsoft/mai-transcribe-2.5` under the Custom API tab to use OpenRouter for
dictation; see [`remote-dictation.md`](remote-dictation.md).

## Request and failure behavior

Cleanup sends one non-streaming `POST` to
`https://openrouter.ai/api/v1/chat/completions` through Hex's `src/net`
client. The JSON body names the configured OpenRouter model, puts Hex's
rewrite instruction in a single user message, sets `stream` to `false`, and
uses `temperature` `0.0`. The provider key is sent as a bearer token.

When the lab or a mode's OpenRouter choice is off, Hex keeps the existing
OpenCode rewrite unchanged. When OpenRouter is chosen, a missing model or key,
an HTTP error, an empty completion, a timeout, or cancellation records the
reason on the processing observation and pastes the corrected transcript
instead. Errors redact the key and are capped to a short single-line message.

The mode's persisted choices live under its existing post-processing settings:
`cleanup_byok` and `cleanup_model`, both omitted from JSON when left at their
defaults. A mode using OpenRouter no longer needs OpenCode processing to be
available, but a managed policy that turns the Remote dictation Lab off still
closes the feature.
