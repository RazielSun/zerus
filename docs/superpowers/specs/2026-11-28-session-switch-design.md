# Switch a session to another agent or account

Status: approved by the owner, 2026-11-28. Replaces the in-place switch design
the owner withdrew the same day as too complex.

## Intent

The person wants to continue a session's work with another agent or another
subscription without carrying anything native across. A switch is a fork onto
a new agent: a new session in the same folder whose first instruction is to
study what the previous agent did and its session's history. The previous
session is archived by default.

## Behaviour

- **Switch…** in Session actions opens a window with: the new session's name
  (tag; by default the current one), the agent (Claude, Codex, Kimi), the
  account (that agent's accounts on the session's computer; the default account
  when none is chosen) and **Archive session** (checked by default).
- `hgs [@host] switch SESSION --agent A [--account ID] [-n TAG] [--keep]
  [--expected-run-id RUN]` does the work by composing existing operations:
  1. With archiving (the default): the ordinary bounded pause of a live session
     (it refuses a busy agent, which then keeps running), then the ordinary
     archive. Archiving comes first so the new session can name the archive and
     can take the same name.
  2. The ordinary launch in the session's folder: `hgs AGENT DIR -n TAG
     [--account ID] -d -- PROMPT`. The prompt is its first message, as for any
     launch with a message.
- The prompt is a fixed template naming the previous session, agent, account
  and model; how to read its Zerus history (`hgs inspect NAME [--archive ID] |
  jq '.message_events[] | {type, detail}'`, its last messages); its native
  transcript file; and to check `git status` and `git log`, summarise the state
  and continue.
- Only Claude, Codex and Kimi sessions with a confirmed conversation switch, to
  Claude, Codex or Kimi.

## Non-goals

Moving a native conversation between accounts, replacing the agent inside a
session, editing the prompt, Activity boundaries, phone controls.

## Approaches

The withdrawn in-place design rebound the session record and transferred
native conversations; it was rejected as too complex. A desktop-only flow
(archive, then the New session launch) was rejected because the New session
dialog's launch path carries worktree and project choices this needs none of;
one CLI command keeps the order and the prompt in one tested place, also usable
by agents.

## Left to the builder

Messages, the exact template wording, the dialog layout.
