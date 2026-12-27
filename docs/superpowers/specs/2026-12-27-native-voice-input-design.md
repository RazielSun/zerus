# Voice input through provider extensions

Architecture approved for prototyping on 2026-12-27. Zerus T-pfrb0d and
T-3d42d5 build on T-iv8wfe. Scope covers **Codex and Claude Code only**.
The [executable contract](../../../design/voice-provider-capabilities/contract.rs)
models routing. It is independent of the installed application.

## Implementation update, 2026-12-27

T-ve35vm adds a [desktop preview](../../voice-messages.md#direct-codex-audio-preview)
for new Linux and macOS sessions. Enable the launch preference on the
conversation host and confirm each recording separately. No persistent
account grant is issued. This supersedes the proposed consent caching below.
The Codex adapter observes the existing terminal connection. A separate
voice client never attaches to a running session. The initial qualifying
combination is the built-in ChatGPT route and `gpt-6.3-astra`. Routim requires
a new spoken challenge after its worker change reaches the service.

## Decision

Use an optional versioned `provider.voice` capability in the existing
[built-in provider registry](../../provider-extensions.md). Each participating
provider accepts an ordinary text turn after transcription. A provider can
also offer a direct audio turn. The host checks both the declared support and
the live session. It owns the final decision and all effects.

| Configuration | Effective input |
| --- | --- |
| Codex, verified App Server connection, qualified endpoint, audio-capable current model, permitted direct input | Send the original WAV as one user turn. No separate speech installation is needed. |
| Codex through either tested Routim profile or another unqualified gateway | Use the selected Zerus speech profile, then send text. |
| Codex in a tracked terminal, unknown model or missing audio support | Use the selected Zerus speech profile, then send text. |
| Claude Code, including a third-party model endpoint | Use the selected Zerus speech profile, then send text. |
| Other provider, or older host without this capability | Preserve current behavior. No new integrations, settings or changed defaults. |
| No permitted route | Retain the playable preview. Offer selection or setup without sending anything. |

No work on OpenCode, Qwen, Hermes, Cursor, Grok or other providers is part of
this change. Their maintainers can register handlers when ready. Keep voice
features already shipped for those providers. Preserve platform restrictions.

## Ownership

| Component | Responsibility |
| --- | --- |
| Existing [composer.recording](../../../client/src/extensions/recording.ts) | Idle recording controls and video availability. It has no access to audio, permission grants, accounts or delivery. Hiding the launcher cannot discard a preview. |
| [Codex](../../../src/providers/codex.rs) | Contribute `provider.voice` with transcription through Zerus and an optional direct adapter. Interpret Codex input modalities and protocol support. Encode native audio items and interpret receipts inside the trusted Codex transport. |
| [Claude](../../../src/providers/claude.rs) | Contribute `provider.voice` with the shared transcript path only. No second transcription implementation, login extraction or microphone automation. |
| Proposed `speech.transcribe` | Optional recognition handler with the existing [GigaAM and compatible HTTP profiles](../../speech-providers.md). Own ASR model setup, credentials, capabilities and recognition jobs on the processing machine. No agent send authority. |
| [Zerus voice host](../../../src/state/voice.rs) | Capture coordination, exact target, permission and policy checks, durable media, revisions, serialization of competing writes, cancellation, native delivery and history. |

A provider's normal text send stays available independently of voice. A
transcriber can return text without operating the conversation. The provider
adapter sees only the facts needed for its decision. Only the single selected
transport receives the payload. Keep the existing trusted Rust boundary for
native capabilities. A catalog manifest, UI package or WASM extension cannot
obtain raw audio or issue a turn merely by advertising a slot.

## Two levels of capability

1. **Installed.** Register `voice` 1.0 through a typed Rust handler.
   Contribute to [the host inventory](../../../src/state/provider_inventory.rs)
   only when a handler exists. Regenerate
   [provider-adapters.json](../../../client/src/extensions/provider-adapters.json)
   from the inventory test and add the capability description to
   [providerAdapters.ts](../../../client/src/extensions/providerAdapters.ts).
   Older versions must still admit existing catalog, launch and history slots.
   Keep the capability optional and negotiate it independently from provider
   availability. Do not query microphones or start services from Extensions.
2. **Usable here.** The conversation host answers `voice profiles` for the
   current target. Return a versioned feature, available choices and bounded
   reason codes. Derive direct support from the exact account context, run,
   thread, authenticated transport generation, effective model and its current
   input modalities. Qualify the actual endpoint and transport version for
   this model separately. An unknown endpoint or changed base URL fails
   closed even when the provider ID and model name are unchanged. Never
   authorize a route from a profile nickname. Do not spend account quota
   on background inference probes.
   Check the audio input shape, delivery proof and the person's authorization.
   A missing session capability cannot enable direct input. An unavailable
   speech service cannot block an independently verified direct route.

In production, use the existing provider IDs and API version rules. The
prototype uses a small registry and synthetic typed evidence. Integrating a
future adapter requires registration, a tested transport and receipt handling.
No provider switch belongs in Activity or the generic voice worker.

## User experience

Keep one microphone. In Settings → Voice input use **Automatic** for new
configurations and retain explicit processing computer, profile and revision
choices for existing users. A fixed local profile always wins. The preview
overflow menu shows the actual route before sending. Show **Direct audio**
only when supported. A person can select the Zerus profile for a single clip
when they need a transcript. Claude needs no redundant mode picker.

Automatic prefers direct audio when authorized and verified. Ask once before
the first disclosure to a new direct destination, with the computer, account
context and model visible. Explain that the model receives the recording and
a transcript may be unavailable. The conversation can retain audio for later
turns. Protect retained audio across account changes, redirects, model
switches, thread forks and resume, even for later text-only requests.
Do not extend permission to a new destination. Keep the existing profile
fallback scoped to the user's selection. Never pick an arbitrary provider.

Pin the selected route to the preview. If it changes or becomes unavailable,
keep the clip and offer reselection. A failed direct-only choice cannot silently
become text. Discovery finishing later never sends anything. When a direct
session is busy, retain its place and wait for an eligible idle boundary.
Never start a competing turn or steer an unrelated one.

The existing [Activity player](../../../client/src/ui/sessions/Activity.tsx)
stays at the recording time throughout. Show the transcript toggle only when
real text exists. Keep the direct route out of the transcribing state.
The normal path needs no technical captions. Failures and uncertain receipts
have explicit actions. The original remains playable even if the extension
later becomes unavailable. For video notes send only the audio track.

## Codex transport prerequisite

Tracked Codex [launches](../../../src/state/lifecycle.rs) use `--no-daemon`.
The installed 0.179.0 rejected combining it with `--remote`, matching the
[Codex CLI implementation](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/cli/src/main.rs#L2617-L2621).
The existing [Codex queue](../../../src/state/input/codex_queue.rs) accepts
text. The short-lived App Server used by account inspection owns no session.
None of these can safely carry a direct audio turn into an existing terminal.

Qualify a separate opt-in launch for **new** Codex sessions. Give a supervised
private App Server sole ownership of the thread. Evaluate the TUI as a client
over a per-run local socket. Prove the same account, hooks, permissions,
working directory, activity stream, terminal controls, queue semantics, task
identity, recovery and stop behavior before exposing this mode. If an external
writer can race the idle check or receipt attribution is incomplete, keep
direct input disabled. Ordinary sessions retain their tracked launches. Never
resume a second copy, rewrite a running command or use a file path as speech.

The [App Server API](https://learn.chatgpt.com/docs/app-server) exposes
`model/list`. Require an explicit `audio` in the resolved model's
`inputModalities`. Use a single [turn/start audio item](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server-protocol/schema/json/v2/TurnStartParams.json)
on the owning connection with the model pinned. Include a short
`[Voice message]` text item in the same input so the TUI displays the
user turn. Keep it out of the transcript and Activity text. Prefer inline WAV, within
validated protocol and history size limits. `localAudio` needs a separately
qualified private file lifecycle. A native transcript is optional.
[Codex internal transcription](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/app-server/src/extensions/audio_transcripts.rs)
serves Guardian under separate feature and auth gates.

[Claude Code dictation](https://code.claude.com/docs/en/voice-dictation)
supports Russian for Claude.ai sign-in. Its microphone workflow has no verified
standalone upload-to-text method in the [CLI](https://code.claude.com/docs/en/cli-reference)
or [Agent SDK](https://code.claude.com/docs/en/agent-sdk/typescript).
Revisit only when a supported recording API can be verified.

## Durability and compatibility

- Reuse the [voice workflow](../../voice-messages.md), its conversation-owned
  WAV and optional MP4, FIFO and receipt journal. Keep the legacy speech request
  unchanged. Advertise a tagged alternative for direct input on compatible
  clients and workers only. A host must never interpret an unknown direct
  request as speech. Fence older workers before enabling the new persisted form.
- At acceptance store the route, original message UUID, target, payload
  fingerprint and current evidence. Revalidate under the existing revision
  guard at handoff. Preserve prompt, permission, cold-cache and cancellation
  gates. Typed messages remain independent. Failure before handoff may return
  to the preview. Do not change the bytes under an offered request ID.
- Speech keeps the current recognition job, status-first recovery and guarded
  text receipt. Direct goes from admission to waiting or delivering and skips
  recognition entirely. Reserve exactly one offer durably before native I/O.
  Correlate thread, turn, client message ID and exact audio item. Do not infer
  acceptance from a matching phrase, an idle agent or an unrelated turn.
- Unknown recognition and unknown delivery remain distinct. A person can
  authorize fresh recognition only when no agent send was offered. Unknown
  native delivery permits receipt reconciliation only. A late reply cannot
  override cancellation or start another route. No automatic replay.
- Do not change Android, Telegram or legacy clients until each can negotiate
  and retain the new route across preview, submission and recovery.

## Checks and next gates

With an isolated Codex 0.179.0 App Server, temporary home, synthetic silent WAV
and a loopback Responses fixture, `gpt-6.3-astra` advertised audio. Inline WAV
and a 120-second local file reached the fixture byte for byte. For
`gpt-6.2-astra` the client still emitted user-item events and completed the
turn while the fixture received only an omission notice. Repeating a
`clientUserMessageId` created two requests. Use it for correlation and keep
replay protection in Zerus. These tests establish transport behavior only.

On 2026-12-27 the native Codex route returned the exact spoken word and
digits for multiple synthetic WAVs. Both tested Routim routes advertised
audio and echoed the original WAV with the client ID, yet failed the same
spoken challenges. Text reached both. A completed turn and a matching
user item establish acceptance by Codex only.
Keep Routim on the Zerus transcript route until separately qualified.
The tests do not locate where audio was lost.

The [terminal demo](../../../design/voice-provider-capabilities/README.md)
ran a real TUI and a second App Server client on a private socket with a
local model fixture. The TUI showed the reply to audio-only input but
omitted the user's turn. Adding a text label in the same turn made it
visible. History preserved the matching `clientId` and original WAV.
The next typed request carried the previous WAV in its model context.

Run the routing checks from the repository root.

```sh
(
  set -eu
  scratch=$(mktemp -d /tmp/zerus-voice-contract.XXXXXXXX)
  trap 'if test -f "$scratch/contract"; then unlink "$scratch/contract"; fi; rmdir "$scratch"' EXIT
  rustc --edition 2024 --test -D warnings design/voice-provider-capabilities/contract.rs -o "$scratch/contract"
  "$scratch/contract"
)
```

The prototype checks selection, fallback, stale evidence, profile pinning,
authorization, extension isolation and one-off admission in memory. The demo
connects to a real App Server with synthetic data. The [native contract](../../../tests/test_codex_voice_native.py)
also exercises the preview through a real terminal and private loopback
provider with synthetic eligibility metadata. Before enabling it by default require two competing workers, restarts on both sides of each
write, cancellation, duplicate requests, a lost response, two accounts, a
remote conversation, a profile edit and a model switch. Verify Activity
playback and transcript behavior throughout. Keep direct audio behind preview
until native session lifecycle and delivery proofs pass.
