import { createSignal } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { convertFileSrc } from "@tauri-apps/api/core";
import { inTauri, onSessionMedia, sessionMedia, sessionMediaCopyImage, sessionMediaCopyPath, sessionMediaExternal } from "../bridge";
import { MAX_REPLY_MEDIA, mediaKind, mediaName, mediaNote, type MediaAnswer, type MediaKind } from "../ui/sessions/media";
import { tr } from "../i18n";

// The media an agent names and the media viewer. Each tile asks the native side once per session and reference;
// the answer grants a token the `zerus-file` scheme serves. Bounded: the oldest
// tiles' states go first, as a long session names many files.

/** Where a reference resolves: the session's computer, its folder (or the open subagent's) and its machine's name. */
export interface MediaScope { sessionKey: string; catalogKey?: string; previewMiB?: number; computer: string; cwd: string; machine: string }

export interface MediaTileState extends Partial<MediaAnswer> { state: MediaAnswer["state"]; stale?: boolean }

/** The viewer's file, titled "<name> — Zerus". */
export interface MediaViewerFile { url: string; token: string; kind: MediaKind; size: number; name: string; remote: boolean; machine: string }

const LIMIT = 128;
const MAX_AUTOMATIC = 4;
const waiting = new Map<string, { scope: MediaScope; href: string; viewers: number }>();
const [tiles, setTiles] = createStore<Record<string, MediaTileState>>({});
const order: string[] = [];
const pending = new Map<number, { key: string; open: boolean; scope: MediaScope; timeout: ReturnType<typeof setTimeout> }>();
let next = 1;
interface Selection {
  scope: MediaScope;
  refs: readonly string[];
  index: number;
  file?: MediaViewerFile;
}

// Keep the opened message's order and target even if Activity virtualizes its row.
const [selection, setSelection] = createSignal<Selection>();
export { selection as mediaSelection };
export const mediaViewer = () => selection()?.file;
let opening: Selection | undefined;
export function closeMediaViewer() {
  opening = undefined;
  setSelection(undefined);
}

/** What tells the owner a media file could not be opened; the Activity wires its toast. */
let notice: (text: string) => void = () => {};
export function onMediaNotice(show: (text: string) => void) { notice = show; }

const keyOf = (scope: MediaScope, href: string) => `${scope.sessionKey}\n${scope.previewMiB ?? ""}\n${scope.cwd}\n${href}`;
const selectedKey = (item: Selection) => keyOf(item.scope, item.refs[item.index]);
/** The URL the webview reads a granted file from. */
export const mediaUrl = (token: string) => inTauri() ? convertFileSrc(`media/${token}`, "zerus-file") : "";

export const mediaTile = (scope: MediaScope, href: string): MediaTileState | undefined => tiles[keyOf(scope, href)];

function remember(key: string, state: MediaTileState) {
  if (!(key in tiles)) {
    order.push(key);
    if (order.length > LIMIT) { const old = order.shift()!; setTiles(produce((all) => { delete all[old]; })); }
  }
  setTiles(produce((all) => { all[key] = state; }));
}

function apply(answer: MediaAnswer) {
  const asked = pending.get(answer.request);
  if (!asked || answer.state === "loading") return;
  clearTimeout(asked.timeout);
  pending.delete(answer.request);
  remember(asked.key, { ...answer, stale: false });
  // A late download may populate its tile, but cannot take over a different
  // selection or reopen a closed dialog.
  const active = selection();
  if (asked.open && opening && selectedKey(opening) === asked.key) {
    const target = opening;
    opening = undefined;
    if (answer.state === "ready") show(target, answer);
    else if (answer.state === "error") notice(mediaNote(answer, asked.scope.machine));
  } else if (active && !active.file && selectedKey(active) === asked.key && answer.state === "ready") {
    show(active, answer);
  }
  drain();
}

function show(target: Selection, answer?: MediaTileState) {
  const { scope, refs, index } = target;
  const file = answer?.state === "ready" && !answer.stale && answer.token && answer.kind
    ? { url: mediaUrl(answer.token), token: answer.token, kind: answer.kind, size: answer.size ?? 0,
      name: answer.name || mediaName(refs[index]), remote: !!scope.computer, machine: scope.machine }
    : undefined;
  setSelection({ scope, refs, index, file });
}

let listening: ReturnType<typeof onSessionMedia> | undefined;
function listen() {
  return listening ??= onSessionMedia(apply).catch((error) => { listening = undefined; throw error; });
}

async function ask(scope: MediaScope, href: string, open: boolean) {
  const request = next++;
  const key = keyOf(scope, href);
  const timeout = setTimeout(() => {
    pending.delete(request);
    remember(key, { state: scope.computer ? "click" : "error", kind: mediaKind(href) });
    drain();
  }, 145_000);
  pending.set(request, { key, open, scope, timeout });
  if (open && scope.computer) notice(tr("Loading %1 from %2…", mediaName(href), scope.machine));
  try {
    await listen();
    const keyOnMachine = scope.catalogKey ?? scope.sessionKey.slice(scope.computer.length + 1);
    const answer = await sessionMedia(request, scope.computer, href, keyOnMachine, open);
    // The event may have answered first; a late "loading" never hides its answer.
    if (answer.state === "loading") { if (pending.has(request)) remember(key, { ...answer }); return; }
    apply(answer);
  } catch (error) {
    if (!pending.delete(request)) return;
    clearTimeout(timeout);
    remember(key, { state: "error", code: "failed", detail: String(error), kind: mediaKind(href) });
    if (open) notice(String(error));
    drain();
  }
}

// Keep only visible tiles in the queue. A scroll past hundreds of references
// must not turn into hundreds of transfers long after the rows leave the screen.
function drain() {
  while (waiting.size && pending.size < MAX_AUTOMATIC) {
    const [key, { scope, href }] = waiting.entries().next().value!;
    waiting.delete(key);
    void ask(scope, href, false);
  }
}

export function previewMedia(scope: MediaScope, href: string) {
  const key = keyOf(scope, href);
  const queued = waiting.get(key);
  if (queued) queued.viewers++;
  else {
    if (tiles[key] || waiting.size >= LIMIT) return;
    remember(key, { state: "loading", kind: mediaKind(href) });
    waiting.set(key, { scope, href, viewers: 1 });
    drain();
  }
  return () => {
    const current = waiting.get(key);
    if (!current || --current.viewers) return;
    waiting.delete(key);
    const at = order.indexOf(key);
    if (at >= 0) order.splice(at, 1);
    setTiles(produce((all) => { delete all[key]; }));
  };
}

export function openMedia(scope: MediaScope, href: string, group: readonly string[] = [href]) {
  const pictures = group.slice(0, MAX_REPLY_MEDIA).filter(ref => {
    const kind = mediaKind(ref);
    return kind === "image" || kind === "animation";
  });
  const refs = pictures.includes(href) ? pictures : [href];
  const target = { scope: { ...scope }, refs, index: refs.indexOf(href) };
  const known = tiles[keyOf(scope, href)];
  opening = undefined;
  if (known?.state === "ready" && !known.stale && known.token && known.kind) {
    show(target, known);
    return;
  }
  if (known?.state === "loading") return;
  opening = target;
  remember(keyOf(scope, href), { state: "loading", kind: mediaKind(href) });
  void ask(scope, href, true);
}

/** Navigation is a preview, never permission to bypass a remote size limit. */
export function selectMedia(index: number) {
  const current = selection();
  if (!current || !Number.isInteger(index) || index < 0 || index >= current.refs.length || index === current.index) return;
  opening = undefined;
  show({ ...current, index }, mediaTile(current.scope, current.refs[index]));
}

export function downloadSelectedMedia() {
  const current = selection();
  if (!current) return;
  const { scope, refs, index } = current;
  const href = refs[index];
  if (mediaTile(scope, href)?.state === "loading") return;
  remember(keyOf(scope, href), { state: "loading", kind: mediaKind(href) });
  void ask(scope, href, true);
}

/** Never retry a copy. A changed grant needs a fresh lookup next time
 * the user opens a tile, including any other tile sharing that token. */
export async function copyMediaImage(file: MediaViewerFile, what: "image" | "path" = "image") {
  try {
    if (what === "path") await sessionMediaCopyPath(file.token);
    else await sessionMediaCopyImage(file.token);
  } catch (error) {
    if (error === "changed") {
      for (const key of order) if (tiles[key]?.token === file.token) setTiles(key, "stale", true);
    }
    throw error;
  }
}

/** "Open in default app", for the viewer's file. */
export function openMediaExternally(file: MediaViewerFile) {
  void sessionMediaExternal(file.token).catch((error) => notice(String(error)));
}
