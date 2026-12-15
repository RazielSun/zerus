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
| Large session lists | Certified paged CLI inventory | Certified paged CLI inventory with FSEvents | Native host inventory |
| Project folders | Manage | Manage | Read-only in public builds, local edits in PC qualification builds |
| Local mobile gateway | Full | Full | Local Codex, Claude and Kimi sessions, documents and attachments with matching CLI |
| Current install guidance | Arch packages or source | Signed application, Homebrew or source | Setup and portable ZIP tracked separately |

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
  layout before publishing a new directory. The files backend supports relative
  worktree links and a restricted set of per-checkout settings. Active sparse
  checkouts, reftable, custom paths and hooks in per-checkout settings still
  require an existing checkout.
- [Leftover cleanup](native-macos-leftover-qualification.md) keeps the branch
  and requires a fresh review. A failed protection check leaves the original
  folder for manual review.
- After an external Homebrew upgrade, the running GUI checks the installed
  bundle locally. Settings shows the app, CLI and service separately.
  [Recovery](installation.md) is per component. A GUI rollback retains the
  installed CLI.

The direct command [send-verified](reference.md) checks an established local
Codex launch using original process identities and the tmux pane on both Unix
hosts. Desktop, mobile, team and tracked-agent sends keep their existing routes.

A private Apple Silicon run of the [inventory fixture](../tests/test_listing_index.py)
built the first certified generation for 20,000 saved sessions in 8.8 seconds.
A metadata-only change refreshed the witness without replacing the generation.
This measures one synthetic catalog on a development Mac. It does not measure
the time to draw the desktop or guarantee a cold-start time on other hardware.

## Updates and remote files

- The desktop resolves links using the session computer's platform and rechecks
  that computer before downloading. An offline peer or unknown platform cannot
  supply a download. Drive paths, file URIs and relative names have separate tests.
- [Update guidance](../client/core/src/updates.rs) follows the selected Stable
  or Nightly Arch package. The VCS package keeps its development workflow.
  Windows compares Nightly sequences when the installation metadata matches the
  running build. Older ZIPs without a stamped release lack that comparison.
- A partial Mac replacement identifies the affected executable or metadata.
  [Recovery](installation.md) uses the known installed cask, independently of
  the chosen update channel. The app never runs the Homebrew command itself.

## Mobile clients

Android and iOS are companion clients. Both depend on the selected gateway
for session actions, terminal access, attachments and voice. Android uses FCM
or a foreground connection and checks the installed build's channel on first
use. An existing channel preference survives an upgrade. iOS uses APNs and
TestFlight distribution. The [Android send path](../mobile/android/app/src/main/java/app/zerus/mobile/OutgoingSend.kt)
and [iOS delivery contract](../mobile/ios/README.md) each allow 45 seconds for attachment preparation
and a separate 45 seconds for submission and receipt acquisition. A failure
before submission stays unsent. An unknown transport outcome retains the
request identity. Both clients accept drive links as well as file URIs.

## Remaining verification and platform limits

| Priority | Workflow | Next check |
| --- | --- | --- |
| P2 | Windows project folders and mobile creation | Exercise drive and UNC project folders, the picker, clone, launch, file reads, Git status and worktree receipts on a Windows PC. Only then enable the [qualification paths](windows-project-folders.md) in regular builds. Mobile paths support local drives only. |
| P2 | Windows voice | The local speech service and detached voice worker still require Unix. Qualify an equivalent Windows worker, cancellation, private storage and receipt recovery before advertising voice. |
| P2 | Interrupted Homebrew switch | The signed fixture, service replacement and recovery tests cover the separate steps. Check a real interrupted cask switch with a draft and a live session in an isolated Mac account. |
| P3 | Additional Mac Git layouts | Active sparse checkout and reftable require distinct index and reference publication support. Use an existing checkout for those repositories. |
| P3 | Mobile delivery | Exercise a slow upload, lost response and reconnect on both physical phones. Confirm that the original receipt is recovered without a second send. |
