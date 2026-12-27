# Built-in provider adapters

Open Settings → Extensions, expand a provider and choose a computer. The
adapter card describes the desktop build. **Last account snapshot** describes
the selected computer. Open Accounts first if there is no snapshot. Changing
the selection reads memory only. It never refreshes accounts, starts a CLI
or connects to an agent service.

## Voice input

The optional `voice` 1.0 entry describes an adapter that can route a recording.
The [Codex adapter](../src/providers/codex_voice.rs) checks native account,
endpoint, thread and model evidence. Claude uses Zerus speech profiles.
Unregistered adapters retain their existing behavior. Inventory alone never
enables audio. Only the conversation host can include `voice_direct_v1` and
the matching `direct` choice in a voice profiles response. The choice binds
a generation UUID, account and model to a specific session and run. See
[Direct Codex audio preview](voice-messages.md#direct-codex-audio-preview).

## What the computer reports

The full `account ls` reply includes an optional `provider_adapters` object.
The [owning CLI](../src/state/provider_inventory.rs) builds it from its
registered handlers and their supported contracts. A scoped account listing
omits this inventory. An example with a single adapter follows.

```json
{"schema":1,"adapters":{"provider.agy":{"catalog":{"major":1,"minor":2},"defaults":{"major":1,"minor":0},"history":{"major":1,"minor":0},"launch":{"major":1,"minor":0}}}}
```

The [desktop projection](../client/core/src/views/accounts/adapters.rs)
accepts up to 32 adapters and 16 slots per adapter. An absent, malformed or
unknown schema means **Not reported**, as on an older CLI. Only a valid
inventory can establish that an adapter is missing. Each required slot must
match the major version and satisfy the minimum minor version. A different
desktop or CLI release number alone says nothing about compatibility.

Program discovery, preview settings, platform restrictions and sign-in
are separate observations. Cursor and Grok share account machinery. Only
the exact native profile attests to its corresponding executable. Differing
account states stay visible as **Varies by account**. OpenCode manages its own
authentication. A failed or offline snapshot is marked as historical and
cannot confirm a current sign-in. These observations grant no launch rights.

## Dispatch map

[Accounts](../src/accounts.rs) owns `listing`, `agent_setup`, profile lookup
and selection. A profile below means a native or managed home selected
before any model lookup. [Inspection](../src/accounts/inspection.rs) supplies
account snapshots. The [session recipes](../src/state/recipes.rs) validate
saved history and reconstruct eligible terminal arguments in `resume_argv`.
The [history registry](../src/state/search/history.rs) decodes public events
for search. A dash in that column means there is no registered public decoder.
Launch options in the table are argument contributions or native code paths.
The owning host retains process control, credentials, conversation identity,
permissions, runtime status and eligibility for Resume, Switch and Fork.

| Adapter | Account and setup | Models and launch | Public history | Continuation and status |
|---|---|---|---|---|
| Claude | Profile, `CLAUDE_CONFIG_DIR` | Profile catalog, JSON defaults, launch options | Claude | `--resume`, [status line](../src/state/claude_statusline.rs) |
| Codex | Profile, `CODEX_HOME` | Profile catalog, active TOML profile then root defaults, launch options | Codex | `resume`, saved transcript and host observation |
| Kimi | Profile, `KIMI_CODE_HOME` | Profile catalog and defaults reader, native arguments | Kimi | `--session`, host observation |
| Qwen | Profile, `QWEN_HOME` | Native arguments | Qwen | `--resume`, saved transcript and host observation |
| Hermes | Profile, `HERMES_HOME` | Native model and provider arguments | Claude reader with Hermes label | `--resume` after [native ID mapping](../src/state/hermes.rs), host observation |
| Antigravity | `native-agy`, terminal capability and preview | Machine catalog, JSON defaults, launch options | Antigravity | `--resume`, [status line](../src/state/agy_statusline.rs) |
| Cursor | `native-cursor` | Verified ACP dialect or terminal fallback | — | Cursor recipe or ACP, selected profile preserved |
| Grok | `native-grok` | Verified unified CLI dialect or terminal fallback | — | Cursor recipe or ACP, selected profile preserved |
| DeepSeek | `native-dsh` | Native route and effort | — | `dsh` binding and resident host |
| OpenCode | `native-opencode`, native service compatibility | Service catalog and offered-model check | — | `opencode` binding and service |

The [defaults and launch registry](../src/providers.rs), [catalog registry](../src/state/effort/providers/mod.rs),
[ACP adapters](../src/cursor/adapters.rs) and [native bindings](../src/state/provider_binding.rs)
are independent. Host observation includes the [terminal backend](../src/state/backend/tmux.rs).
Register a handler for each contributed capability and regenerate the
[desktop inventory](extensions.md#provider-contracts-on-the-owning-computer).
Adding a catalog using an existing input type requires no new branch in
account model selection. A new native backend still needs lifecycle,
identity, account and permission integration in the host.

## Catalog boundaries

* **Antigravity, catalog 1.2.** The [host](../src/accounts/agy_catalog.rs)
  owns the machine cache and bounded command. The [adapter](../src/providers/agy.rs)
  groups effort variants and resolves native IDs. Session reads use cached
  data only. Account model settings may refresh after ten minutes. Missing
  or future timestamps cannot certify freshness. A failed refresh can
  retain stale choices. An explicit selection is checked and resolved
  against one snapshot. The Accounts listing reports only file modification
  time for this cache, which is independent of the catalog acquisition time.
* **OpenCode, catalog 1.3.** The [host](../src/state/opencode/catalog.rs)
  resolves service and location, filters and normalizes eligible rows and
  checks the final model at launch. The [adapter](../src/providers/opencode.rs)
  deduplicates in service order, keeps an eligible default within the
  10,000-row cap and ranks the short list. It receives no credentials,
  path or service connection. Only the matching home cache may back the
  account view. Folder choices stay scoped to the requested folder.
  The snapshot distinguishes service time from a cached result.

## Acceptance

### Offline upgrade

Use Python 3.11 or later, tmux and two trusted, standalone Unix `hgs`
executables. Choose a legacy build with account model defaults and session
IDs from before the host inventory was added. Choose a candidate whose
registrations match the desktop inventory in this checkout. Supply absolute
paths. Neither executable needs to be installed.

```sh
python3 -B tests/qualify_provider_upgrade.py \
  --legacy /path/to/legacy/hgs --candidate /path/to/candidate/hgs
```

The [fixture](../tests/qualify_provider_upgrade.py) uses a temporary home,
private account directories, an isolated tmux socket and synthetic providers.
It replaces only the copied CLI inside the fixture. The legacy and current
executables use the same test state. The workflow checks the following.

1. List two accounts with disjoint model catalogs. Confirm that the legacy
   listing lacks the adapter inventory. Start a synthetic Codex session with
   a selected account, model and reasoning effort. Send a unique first turn.
2. Replace the CLI while the child is active. Verify every reported adapter
   and version against the checked-in inventory. A scoped account listing
   must still omit the host inventory. Check the OpenCode home cache and
   refusal of a foreign location with the service stopped. Check a fresh
   Antigravity catalog, cache reuse and stale fallback after a failed refresh.
   The Antigravity launch preview remains off.
3. Send another turn to the running agent. Check its PID, supervisor and run.
   Change both defaults, pause and explicitly resume the same session.
   The new run must keep the original account directory, model, effort,
   session and conversation. Compare all three turns in the agent transcript
   and in the host's public event history.

Exit zero emits a JSON report with both CLI versions and executable SHA-256
digests. Keep it with the platform and candidate source identity. A failed
check produces no success report.

### Additional release checks

1. Compare a current CLI, one without inventory and one with an older slot
   minor. Check missing and malformed replies, an offline computer and a
   removed selection. Opening cards or switching computers must cause zero
   account or service requests.
2. With isolated profiles, compare model and effort choices before and
   after a cache refresh. Test missing and stale files, a folder with
   different service models, a truncated list and a displaced default.
3. On a working host, record the selected account, model, conversation and
   process identity. Update the desktop and CLI with the session active.
   Verify continuity without restarting its native process. Separately
   resume a stopped fixture and compare its account, model and history.
   Keep authenticated runs opt-in. The offline exercise covers the CLI
   handoff and synthetic agents. Real provider behavior, a live OpenCode
   service, GUI replacement and mixed physical hosts need separate evidence.
