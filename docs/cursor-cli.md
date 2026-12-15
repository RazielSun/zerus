# Cursor CLI / Grok Build

Cursor is a separate `cursor` provider and `native-cursor` account. Zerus uses
`cursor-agent`, then `grok`, from PATH. It never uses the Cursor editor executable
or an unrelated `agent`. No token import, managed credential directory, API key,
configuration rewrite, hook installation or automatic approval is involved.
`hgs account login native-cursor` runs the CLI's own interactive subscription
login. Complete sign-in yourself in Terminal.

## Verified capability boundary

The initial base `e3d9ed6cd` and the updated main `5dc84da59` contained no
Cursor provider adapter. Public probes on 2026-12-14 established the following.

- `grok 2.0.21 (87734434fd21, public 1.0.112) [unified]` from `cursor-agent --version`.
- `--cwd`, `--session-id`, `--resume`, `--model` in top-level help;
  `agent --no-leader stdio` in agent help.
- An isolated, unauthenticated ACP `initialize` returned protocol 1,
  `loadSession: true`, session list/resume/close capabilities, the `grok.com`
  authentication method labelled Cursor, and a model state with `default` / Auto.
- Isolated `whoami --format json` returned `isAuthenticated: false`.
  Only this Boolean is projected into the account authentication status.

No real `session/new`, prompt, sign-in or paid request was used for qualification.
The older Cursor Agent 2026.12.10 was not available for native testing. Its dated
version/help dialect is treated separately and gets Terminal fallback. Its old
flags are never assumed to work with Grok Build.

The adapter requires both the verified Grok 2 unified identity and public help
markers, then negotiates ACP v1 at runtime. Unsupported versions remain native
terminal sessions with an explanation. The native process is private to the
supervised run (`--no-leader`), with the project's working directory passed to
`session/new` or `session/load`. The adapter advertises no client filesystem or
terminal execution capabilities and adds no bypass or autoapproval switches.

Protocol references: [Grok agent mode](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/15-agent-mode.md),
[ACP session setup](https://agentclientprotocol.com/protocol/v1/session-setup),
[ACP tool calls](https://agentclientprotocol.com/protocol/v1/tool-calls),
[Grok extension handler](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/src/headless/ext_protocol.rs).
The question response contract is also described in the
[independent ACP capture](https://github.com/srwebstudiobd/grok-build-unofficial/blob/main/docs/acp-findings.md).

## Use

```sh
hgs cursor /path/to/project --new -n example -d --account native-cursor
hgs cursor /path/to/project --new -n selected -d -- --model MODEL_ID
hgs inspect cursor/project/example
hgs resume cursor/project/example -d
```

Desktop offers Cursor in New session, Accounts, session grouping and Teams role
choices. Teams uses the native account's public sign-in verdict; unavailable
quota is not invented. Account defaults remain available when no model catalog
has been reported. Session model names/options come only from ACP. Selecting a
model on launch is supported; runtime model/effort controls are unavailable.
Teams' standing trust/permission confirmations do not extend to Cursor.

Activity shows streamed text, tool starts/completions, status and pending cards.
Completed replies and prompts use Zerus's existing bounded, paged journal.
Follow-up uses `session/prompt`, Stop uses `session/cancel`, and resume requires
advertised `loadSession` support and the exact saved native conversation ID.
The native CLI retains its own history. Replaying a load does not duplicate
Zerus history; importing arbitrary conversations' earlier native history into
Activity is not supported.

`session/request_permission` offers only the native one-time allow/reject
options. Select the option on the Activity card and choose **Submit answer**.
No option is selected by default. `_x.ai/ask_user_question` supports bounded
single/multiple choice and free-text answers. Each card is bound to the run, conversation, connection and
exact RPC request, with a content fingerprint and durable answer receipt.
Changing, cancelling, completing or disconnecting retires its authority. Unknown
delivery never triggers automatic replay. Neither ordinary questions nor
permissions are automatically answered.

The Terminal tab displays the same ACP exchange and accepts messages, `/stop`,
`/quit`, and `/answer QUESTION_ID OPTION_ID` for one-time permission cards.
Answer structured questions in Activity. To use the full native TUI instead:

```sh
hgs cursor /path/to/project --new -n native -d -- --zerus-terminal
```

Terminal fallback does not claim Activity, UI answer, model, quota or native
conversation tracking that it cannot establish. Use native TUI commands there
for unsupported interactions, including plan-exit extensions, persistent
permission policy, attachments, slash commands, compaction, forks and opaque
non-UUID session IDs. The adapter reports unsupported requests rather than
approving them. Subscription quota remains available through the CLI's `usage`
command; no stable authenticated quota payload was verified in this work.
Thought chunks are not copied into Activity. Transport frames, pending cards,
active tools and live reply buffers have explicit bounds; oversized interactions
fail with a Terminal explanation.

## Isolated local validation

Do not run an installer or replace an installed application to test this branch.
Build `target/debug/hgs` using Rust 1.100.1, then run:

```sh
cargo build --locked --bin hgs
python3 -m unittest discover -s tests -p test_cursor_native.py -v
cargo test --locked --bin hgs state::cursor::
cargo test --locked --bin hgs desktop::teams::timers::native::tests::cursor_doorbells
cargo test --locked --manifest-path client/core/Cargo.toml
(cd client && npm run check && npm test -- --maxWorkers=2)
```

The Python suite uses a private HOME, XDG and HGS configuration, a private tmux
socket, and `tests/fixtures/cursor_agent.py`. It invokes only this clone's built
hgs, blocks discovery of unrelated installed agents, and makes no model/network
requests. A sandbox must permit its private tmux socket. Native upstream contract
suites for other providers and authenticated Cursor calls were not run.

For a separate desktop development build, use the default
`client/src-tauri/tauri.conf.json`: its identity is `dev.zerus.next`, product
`Zerus Next (dev)`. Do not apply a switch/release config or set
`ZERUS_CLIENT_SINGLE_INSTANCE`, `ZERUS_CLIENT_NOTIFICATIONS`,
`ZERUS_CLIENT_DESKTOP_SERVICE` or `ZERUS_CLIENT_WATCHDOG` to `1`.
A canonical `com.hgdev.hgs-tray` build shares the installed application's guard
regardless of HOME or XDG overrides and is unsuitable for this separate test.
Follow `client/README.md` (`cd client; npx tauri dev`) and use
`ZERUS_CLIENT_HGS` pointing to this checkout's `target/debug/hgs`. Set a new
absolute `HGS_CONFIG_DIR` and `HGS_STATE_DIR` and private `XDG_*` directories for
that process. Use a private HOME for fixture testing. For a deliberate real
subscription test, native sign-in remains on the person's account; do not copy
tokens into the fixture HOME. Keep the application state and tmux socket
separate from the installed Zerus. Do not use the installation/updater scripts.

### Checks for the updated main

The results below predate the main update and the fixes to approvals, Teams
delivery and idle polling. Use a fresh test binary from this working tree.
Include the untracked adapter and fixture files when transferring the changes.

- Check both one-time choices on separate permission requests. The peer must
  receive exactly one response for each request. No late selection may reach
  a cancelled turn.
- Verify that the Teams timer accepts a matching `cursor_acp` submission and
  rejects another session, conversation, request, digest or transport.
- Check that idle mailbox polls avoid the shared writer lock and a consumed
  command cannot be claimed again. Stop must target the current turn.

### Earlier local validation on 2026-12-15

- Built the local `hgs` binary; `cargo check` passed for the Tauri host.
- Five private tmux/ACP integration tests passed, including explicit permission,
  question, duplicate/stale response, follow-up, cancellation, disconnect,
  legacy Terminal fallback, pause/resume and archive/restore.
- 356 selected CLI Rust tests passed (7 opt-in tests ignored), covering discovery,
  ACP, accounts, input, questions, resume recipes, Teams and indexed state.
- Desktop core: 2,442 unit tests and 32 launch tests passed (13 opt-in tests
  ignored); the final account-catalog adjustment also passed its 15 unit tests.
- Frontend: 5,459 tests passed, 5 skipped; TypeScript check passed.
- Source/privacy checks and the UI separator check passed.

These are fixture and compilation results, not evidence of authenticated model
execution or compatibility with every upstream agent release. Grok's `usage`
command requires its background service in this release; the adapter does not
start that service merely to display an account.
