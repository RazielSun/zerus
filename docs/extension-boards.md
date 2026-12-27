# Add a local task board

A package can add a page to **Boards**, a **Board** tab to Sessions, or
both. Zerus renders the controls and stores the records on this computer.
The package receives no task text, messages or session API. Someone with
access to the local desktop can use the same commands from an AI agent.

| Slot at minor 0 | Query | Required grant | Visible records |
| --- | --- | --- | --- |
| `workspace.page/1` | `board.tasks/1` | `board.tasks.render/1` | All tasks in this installation's board |
| `session.tab/1` | `board.assigned/1` | `board.assigned.render/1` | Only tasks explicitly linked to the selected computer and conversation |

These are separate contracts. A package version orders updates. Check support
using `hgs extension describe` and the installed desktop's compatibility
review. The Zerus build number alone says nothing about either contract.

## Try it

In an empty directory, make and inspect a [sample](../crates/extension-contract/examples/board.json).

```sh
hgs extension create ember.board board > board.json
hgs extension dev board.json
hgs extension validate board.json
hgs extension board --describe
```

For a workspace alone, compose this draft with `hgs extension compose -`.

```json
{"id":"ember.board","version":"1.0.0","contributes":[{"id":"queue","query":"board.tasks/1"}]}
```

Review the file in **Settings → Extensions** or follow the
[installation guide](extension-author.md). Enable the reviewed version.
Use **Boards** to choose a provider and create a task. Open a session's
**Board** tab and create another task there. The second task appears in
both places. Changing the assignee preserves the link. Moving to a
different conversation changes the tab's selection. An unbound workspace
task never appears in a tab. A tab requires a stable computer and conversation
identity. A subagent activity view does not supply one.

An assignee is a label. It grants no authority, sends no notification and
starts no agent. A binding is a local association, not proof of membership.
The CLI accepts synthetic UUIDs without looking up a live session. Neither
grant provides an authenticated reviewer role, native Tasks access, a Teams
worker, remote synchronization, arbitrary UI code or a new execution grant.

## Operate from an agent

Use one UTF-8 JSON object per call, up to 8192 bytes. Pass a regular local
file or `-` for stdin. The offline check validates the request syntax only.
It never opens the store or predicts whether a transition will succeed.
Unknown, duplicate and null fields are rejected.

The following shell example uses jq and Python 3. It reads the current
installation and writes one **new** task after you choose to run the last
command. Use an unused task ID. Save the exact request before submitting.

```sh
set -eu
hgs extension installed > installed.json
jq -e --arg id ember.board '
  .revision as $p | .packages[] | select(.id == $id and .enabled) |
  {api:"board.tasks/1",id,digest,packageRevision:$p,action:"list"}
' installed.json > list.json
hgs extension board list.json > page.json
jq --arg rid "$(python3 -c 'import uuid; print(uuid.uuid4())')" \
   --slurpfile board page.json '
  . + {action:"create",revision:$board[0].revision,requestId:$rid,
       task:"review-42",title:"Check the release notes",assignee:"Reviewer"}
' list.json > create.json
hgs extension board --check create.json
hgs extension board create.json
```

The desktop checks the installed package ID, digest, enabled state, safety
policy and specific contribution on every operation. Use the top-level
`revision` of `installed` as `packageRevision`. The board has a separate
`revision` shared by all its views. A successful write advances it once.
Both the event and the task change commit in one SQLite transaction.

For a tab, use `"api":"board.assigned/1"` and include `binding` on every
call, including history, events, writes and receipts.

```json
{"machine":"10000000-1111-4444-aaaa-000000000001","conversation":"20000000-1111-4444-aaaa-000000000001"}
```

Omit `binding` entirely for the workspace. A change to another conversation
may advance the board revision and make an open tab stale. It cannot
return that conversation's task, event or receipt in the tab.

### Read and resume

All successful responses include `apiVersion: 1`, `kind: "zerus-board"`,
the request's identity fields, action and current board revision.

| Action | Additional fields | Result |
| --- | --- | --- |
| `list` | optional `cursor` | Up to 20 tasks, latest creation first |
| `history` | `task`, optional `cursor` | Up to 20 events on one task, newest first |
| `watch` | `revision` | `changed` reports a different board revision |
| `events` | `after`, initially 0 | Up to 20 events in increasing revision order |
| `receipt` | `requestId` | Original committed event under `receipt` |

For list and history use `next` as the next request's `cursor`. Subsequent
inserts do not move earlier boundaries. For events, process each page
before saving `next` as `after`. On the last page use the response revision.
Pin the installation and scope. Stop on a changed package revision,
check the installation and reload the snapshot before resuming. Never
carry a saved position across removal and reinstallation.

### Write and reconcile

Each write requires `task`, the current board `revision` and a fresh
`requestId`. UUIDs must be nonzero, canonical and lowercase. Task IDs match
`^[a-z0-9][a-z0-9_-]{0,63}$`. Trim nonempty text. Title, assignee and
note limits are 160, 60 and 500 Unicode scalar values. Only notes allow
line feeds. Control and direction override characters are rejected.

| Action | Extra fields | Effect |
| --- | --- | --- |
| `create` | `title`, `assignee` | New ID becomes `todo` with attempt 0 |
| `start` | none | `todo` becomes `working`, increment attempt |
| `submit` | `note` | `working` becomes `review` |
| `return` | `note` | `review` becomes `todo`, keep report |
| `reassign` | different `assignee` | Any unfinished task returns to `todo` |
| `accept` | none | `review` becomes `accepted`, final |

On success compare `receipt.requestId`, `receipt.task`, `receipt.action`
and `receipt.revision` with the intended change. On an uncertain result
never replay the write. Query the original receipt under the same pins.

```sh
jq '{api,id,digest,packageRevision,requestId,action:"receipt"}' create.json |
  hgs extension board -
```

If the receipt is absent or ambiguous, inspect task history and current
state before making any new decision. `conflict` also covers a reused
request ID, unavailable task, incorrect binding or invalid transition.
For `stale`, reload both revisions. For `permissions`, check the enabled
package and grants. A `busy` response means another operation held the package
lock and this request did not reach the board. Wait for the next read,
refresh both revisions and review the action. Never automate write retries.
For `storage`, inspect the private store before continuing. The CLI reports a fixed hint and a field path where possible.

## Storage and recovery

Each installation gets a private database in `extension-boards-v1` beside
the package store. Disabling, updating and rolling back keep the board.
An update or rollback starts disabled. A version without the matching
contribution has no access to the retained records. Removal disconnects
the database. Reinstallation starts a new board even with the same package
ID and digest. Disconnected files are retained locally.

Keep a consistent backup of the entire private package store and board
directory together while there are no writers. A missing database or an
installation mismatch stops access. Restoring an older coherent backup
can lose subsequent decisions. The local journal is not a remote replica.
