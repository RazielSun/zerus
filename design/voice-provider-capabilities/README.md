# Codex voice transport demo

This prototype tests two separate questions. Can a terminal and a voice
client share a conversation? Can the selected model hear an audio turn?
See the [extension design](../../docs/superpowers/specs/2026-12-27-native-voice-input-design.md)
for delivery and privacy requirements.

## Repeat the terminal test on Linux

Use Node with Zstandard support, the dependencies installed by `npm ci` in
`client/`, Rust 2024, Codex CLI, tmux, espeak-ng and FFmpeg. Tested with
Codex 0.179.0 and Node 26. Run from the repository root.

```sh
node design/voice-provider-capabilities/terminal-demo.mjs
```

Append `--report NEW_FILE.html` to retain a standalone report. The generated
file contains a playable synthetic WAV, dated live results and the new
terminal excerpt. The script refuses to overwrite an existing report.
Opening it needs no network connection.

The demo creates its own home, empty project, private tmux socket and
Codex App Server Unix socket. It compiles the Rust routing prototype and
checks the current model inputs. Only the test endpoint qualifies. The
Responses fixture listens on loopback. No sign-in or live inference is
needed. The demo removes its temporary directory on exit.

1. The interactive Codex terminal starts a thread and sends typed text.
2. A second client sends one labeled WAV on the idle thread. The fixture
   checks the audio item byte for byte. The label keeps the user turn
   visible in the terminal.
3. The same terminal sends text again. The test checks the three turns,
   exact thread, voice turn, client ID and audio in history. It reports
   whether the later model request includes the previous audio.

This is a private three-turn fixture. Its single loaded thread, full history
read and idle observation are suitable only for this test. Production needs
pinned identities, bounded reads, exclusive admission across clients and
durable recovery. The demo cannot attach to a running Zerus session.

## Separate live comparison on 2026-12-27

With permission, use the official CLI and the intended account for each
test. Live checks consume quota. The demo never initiates them. Each trial
used a fresh ephemeral thread in a temporary working directory through
`codex app-server --listen stdio://` with tools disabled, read-only sandbox,
`gpt-6.3-astra` and low reasoning effort. No user recordings were used.

Send the generated WAV as an inline `audio` item with the text label
`[Voice message]` in the same `turn/start`. Instruct the model to follow
typed or spoken instructions, avoid guessing and say it heard no audio
if a voice request is inaudible. Keep the spoken answer out of text, paths
and thread metadata. Verify the exact client ID and echoed WAV separately
from scoring the answer. Use a separate typed instruction for the control.

| Connection | Input advertised | Same WAV, spoken target “лимон 4728” | Typed control “лодка 3825” |
| --- | --- | --- | --- |
| Native Codex | Audio | Exact | Exact |
| Routim A | Audio | No sound | Exact |
| Routim B | Audio | No sound | Exact |

The same WAV had SHA-256 prefix `6ed96f72ebe2def1` on all three routes.
The outcome also held for a second labeled challenge and a WAV with just
a generic listening instruction. Native Codex handled an audio-only request
too. In an earlier trial it misheard a noun while preserving all four digits.
These are transport checks on synthetic Russian speech, with no estimate of
dictation accuracy. Neither the CLI echo nor the live responses identify
where the two Routim paths lost usable audio.
