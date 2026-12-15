# Platform parity review, 16 December 2026

The host running the agent determines which operations are possible. A Mac
controlling a Linux session can use the Linux host's capabilities. The desktop
client and the mobile gateway have separate responsibilities. This comparison
covers implemented paths in the source tree. Public packages can lag behind.

## Desktop hosts

| Workflow | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Local terminal sessions | tmux | tmux | Optional native host with ConPTY |
| Remote sessions, Activity, replies, tasks | Shared desktop client | Shared desktop client | Shared desktop client |
| Send, reply, compact and continue, resume, task delivery after handoff | Desktop service | Desktop service with live CLI verification | Direct desktop calls |
| Forward a child's question to its parent | Supported | Supported | Stays with the person |
| Create a linked worktree through the local service | Git bound to directory descriptors | Separate writes in held directories for supported Git layouts | Service creation unavailable |
| Delete files left after Git removal | Explicit guarded action | Explicit action with protected directory removal | Unavailable |
| Large session lists | Certified paged CLI inventory | Canonical inventory, no certified page cursor | Native host inventory |
| Project folders | Manage | Manage | Local catalog overlay is read-only |
| Local mobile gateway | Full | Full | Existing local Codex, Claude and Kimi sessions |
| Current install guidance | Arch packages or source | Signed application, Homebrew or source | Stable Setup, portable ZIP and Nightly ZIP |

Service-owned actions require the selected service, its original authority
and the relevant capability. A running service alone does not establish
readiness. See [desktop handoffs](../client/src-tauri/src/desktop_service.rs),
[Windows registration](desktop-windows-mode.md), [Windows project folders](windows-project-folders.md)
and [Windows gateway](mobile-deployment.md#windows-gateway).

### What changed on Mac

- The service supports the background messaging and question workflows in the table.
  [CLI verification](../client/core/src/macos_notify/peer/installation/same_image.rs)
  runs before the parent releases original input.
- [Worktree creation](desktop-creation-worktree.md) checks the repository
  layout before publishing a new directory. Empty per-checkout settings are
  supported. A sparse checkout, custom checkout settings, reftable or an
  unsupported Git version can require an existing checkout.
- [Leftover cleanup](native-macos-leftover-qualification.md) keeps the branch
  and requires a fresh review. A failed protection check leaves the original
  folder for manual review.
- After an external Homebrew upgrade, the running GUI checks the installed
  bundle locally. Settings shows the app, CLI and service separately.
  [Recovery](installation.md) is per component. A GUI rollback retains the
  installed CLI.

The Linux-only direct command `send-verified` can validate a Codex launch
after a wall-clock mismatch. Ordinary desktop, mobile, team and tracked-agent
delivery uses the established send routes. Compare [CLI capability selection](../src/cli.rs)
and [the reference](reference.md). The paged listing gap matters more for
large inventories. Measure first paint, first usable page, memory and
correctness during continuous rename and message traffic on both systems.

## Mobile clients

Android and iOS are companion clients. Both depend on the selected gateway
for session actions, terminal access, attachments and voice. Android uses FCM
or a foreground connection and checks the installed build's channel on first
use. An existing channel preference survives an upgrade. iOS uses APNs and
TestFlight distribution. The [Android send path](../mobile/android/app/src/main/java/app/zerus/mobile/OutgoingSend.kt)
and [iOS delivery contract](../mobile/ios/README.md) budget attachment work
differently. Test slow attachments and a lost response with the same original
receipt after reopening each app.

## Recommended next work

| Priority | User impact | Acceptance check |
| --- | --- | --- |
| P1 | Remote Windows file links can resolve as POSIX paths and disable Download. | Use the verified peer platform in [session files](../client/src-tauri/src/session_files.rs). Cover drive letters, relative paths, file URIs and offline or unknown peers. |
| P1 | [Update guidance](../client/core/src/updates.rs) can name the old Arch package after a channel change, send an installed Windows user to ZIP, or miss a newer Nightly of the same product version. | Test both Arch channel directions, installed versus portable Windows and two Nightlies with equal product versions. Retain the existing feed contract. |
| P2 | Large Mac inventories lack Linux's certified CLI paging. | Qualify coverage loss, interrupted writes, stale cursors and bounded resync with large inventories before enabling the marker. |
| P2 | The Windows gateway cannot create sessions or browse files, and the local project overlay lacks native writers. | Qualify file reads and new sessions first, then project mutations, worktree operations and voice on a Windows PC. |
| P2 | A partial desktop upgrade still needs component-specific recovery. | Test an interrupted real cask switch with a draft and an active session in an isolated Mac account. Verify a single retry of the affected component and service reconnection. |
| P3 | Some Mac Git layouts and the Linux launch-proof command lack a Mac equivalent. | Qualify new layouts with real Git and swapped metadata. Require equivalent native process evidence before exposing any additional delivery command. |
| P3 | Mobile send timeouts differ under slow upload. | Check both phones for an actionable unknown result and no duplicate delivery after reconnect. |
