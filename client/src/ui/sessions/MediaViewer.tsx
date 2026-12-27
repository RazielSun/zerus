import { For, Show, createEffect, createSignal, on, onCleanup, onMount, untrack } from "solid-js";
import { closeMediaViewer, copyMediaImage, downloadSelectedMedia, mediaSelection, mediaTile, mediaUrl, mediaViewer, openMedia, openMediaExternally, previewMedia, selectMedia, type MediaScope, type MediaViewerFile } from "../../store/media";
import { MEDIA_TILE, mediaClock, mediaFailure, mediaKind, mediaName, mediaNote } from "./media";
import { attachVideo, previewFrame, type VideoSource } from "./activity-video";
import { Icon } from "../lib/icons";
import { tr } from "../../i18n";

// Media previews (a 320 x 180 tile per picture, animation or video an agent
// names, its name on a dark strip and a play mark on a video) and the media
// viewer. Pictures and animations share one message-scoped gallery. Videos
// keep their own player. Copying uses the currently displayed file grant.

function VideoFrame(props: VideoSource & { failed: () => void }) {
  let canvas!: HTMLCanvasElement;
  onMount(() => onCleanup(previewFrame(canvas, props, props.failed)));
  return <canvas ref={canvas} aria-hidden="true" />;
}

function MediaTile(props: { scope: MediaScope; href: string; quiet?: boolean; open: () => void }) {
  const [broken, setBroken] = createSignal(false);
  const [visible, setVisible] = createSignal(false);
  // A quiet guess can already be missing at mount. A later explicit retry
  // can restore its button without remounting this tile.
  const observe = (button: HTMLButtonElement) => {
    let active = true;
    onCleanup(() => { active = false; setVisible(false); });
    if (typeof IntersectionObserver === "undefined") { setVisible(true); return; }
    const observer = new IntersectionObserver(([entry]) => { if (active) setVisible(entry.isIntersecting); });
    observer.observe(button);
    onCleanup(() => observer.disconnect());
  };
  createEffect(() => {
    const scope = props.scope, href = props.href;
    if (visible()) {
      const cancel = untrack(() => previewMedia(scope, href));
      if (cancel) onCleanup(cancel);
    }
  });
  const tile = () => mediaTile(props.scope, props.href);
  const kind = () => tile()?.kind && tile()!.kind !== "none" ? tile()!.kind! : mediaKind(props.href);
  const url = () => tile()?.state === "ready" && tile()?.token ? mediaUrl(tile()!.token!) : "";
  createEffect(() => { url(); setBroken(false); });
  const note = () => broken() ? mediaFailure(kind()) : mediaNote(tile(), props.scope.machine);
  const manual = () => tile()?.state === "click";
  const name = () => tile()?.name || mediaName(props.href);
  // A guessed picture (a tool group's) that is not on this computer is not
  // shown: only a picture the agent named says "Not found".
  const hidden = () => props.quiet && tile()?.state === "error" && (tile() as { code?: string } | undefined)?.code === "missing";
  return (
    <Show when={!hidden()}>
    <button ref={observe} disabled={!tile() || tile()?.state === "loading"} class="media-tile" classList={{ manual: manual(), video: kind() === "video", empty: !url() || broken() }} data-media={props.href}
      style={{ width: `${MEDIA_TILE.width}px`, height: `${MEDIA_TILE.height}px` }} title={props.href}
      aria-label={manual() ? tr("Download %1", name()) : kind() === "video" ? tr("Play %1", name()) : tr("Open %1", name())} onClick={props.open}>
      <Show when={url() && !broken()}>
        <Show when={kind() === "video"} fallback={<img src={url()} alt="" draggable={false} onError={() => setBroken(true)} />}>
          <Show when={visible() && url()} keyed>
            {(src) => <VideoFrame url={src} token={tile()!.token!} size={tile()?.size ?? 0} failed={() => setBroken(true)} />}
          </Show>
        </Show>
      </Show>
      <Show when={manual()}><span class="media-download"><Icon name="download" size={16} />{tr("Download")}</span></Show>
      <Show when={kind() === "video" && !manual()}><span class="media-play" aria-hidden="true"><svg viewBox="0 0 48 48" width="44" height="44"><path d="M18 12L36 24L18 36Z" /></svg></span></Show>
      <Show when={note()}><span class="media-note">{note()}</span></Show>
      <span class="media-name ell">{name()}</span>
    </button>
    </Show>
  );
}

/** The previews under a message or a tool group. */
export function MediaStrip(props: { scope: MediaScope | undefined; refs: readonly string[]; quiet?: boolean }) {
  const open = (href: string) => {
    const scope = props.scope;
    if (!scope) return;
    const refs = props.quiet ? props.refs.filter(ref => mediaTile(scope, ref)?.code !== "missing") : props.refs;
    openMedia(scope, href, refs);
  };
  return (
    <Show when={props.scope && props.refs.length}>
      <div class="media-strip"><For each={props.refs}>{(href) => <MediaTile scope={props.scope!} href={href} quiet={props.quiet} open={() => open(href)} />}</For></div>
    </Show>
  );
}

function Player(props: { file: MediaViewerFile }) {
  let video!: HTMLVideoElement;
  const [playing, setPlaying] = createSignal(false);
  const [position, setPosition] = createSignal(0);
  const [duration, setDuration] = createSignal(0);
  const [error, setError] = createSignal(false);
  onMount(() => {
    const detach = attachVideo(video, props.file, () => {
      detach();
      setError(true);
    });
    onCleanup(detach);
  });
  return (
    <div class="media-player">
      <Show when={!error()} fallback={<div class="media-broken" role="status">{tr("This video cannot be played.")}</div>}>
        <video ref={video} class="media-video" playsinline
          onPlaying={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => setPlaying(false)}
          onLoadedMetadata={(e) => setDuration(Number.isFinite(e.currentTarget.duration) ? e.currentTarget.duration * 1000 : 0)}
          onTimeUpdate={(e) => setPosition(e.currentTarget.currentTime * 1000)} />
        <div class="media-controls">
          <button class="btn small" data-media-play disabled={!duration()} onClick={() => { if (video.paused) void video.play().catch(() => {}); else video.pause(); }}>{playing() ? tr("Pause") : tr("Play")}</button>
          <input type="range" class="media-position" aria-label={tr("Seek")} disabled={!duration()} min={0} max={Math.max(1, Math.round(duration()))} value={Math.round(position())}
            onInput={(e) => { video.currentTime = Number(e.currentTarget.value) / 1000; }} />
          <span class="media-time tabular">{mediaClock(position())} / {mediaClock(duration())}</span>
        </div>
      </Show>
    </div>
  );
}

const copyChord = () => document.documentElement.dataset.platform === "macos" ? "⌘C" : "Ctrl+C";

// A page-level menu would be inert behind the modal viewer. Use the same
// top layer as a dropdown inside a dialog and keep Escape local to the menu.
function PictureMenu(p: { x: number; y: number; copy: (what: "image" | "path") => void; close: () => void }) {
  let layer!: HTMLDialogElement;
  let menu!: HTMLDivElement;
  onMount(() => {
    layer.showModal();
    menu.style.left = Math.max(8, Math.min(p.x, innerWidth - menu.offsetWidth - 8)) + "px";
    menu.style.top = Math.max(8, Math.min(p.y, innerHeight - menu.offsetHeight - 8)) + "px";
    window.addEventListener("blur", p.close);
    onCleanup(() => { window.removeEventListener("blur", p.close); layer.close(); });
  });
  return (
    <dialog class="dropdown-layer" ref={layer} aria-label={tr("Copy image")}
      onCancel={(e) => { e.preventDefault(); e.stopPropagation(); p.close(); }}
      onClick={(e) => { if (e.target === layer) p.close(); }}>
      <div ref={menu} class="menu" role="menu" data-shortcut-context="none">
        <button class="menu-item" role="menuitem" onClick={() => p.copy("image")}>
          <Icon name="copy" size={14} />{tr("Copy image")}<span class="kbd">{copyChord()}</span>
        </button>
        <button class="menu-item" role="menuitem" onClick={() => p.copy("path")}>
          <Icon name="copy" size={14} />{tr("Copy path")}
        </button>
      </div>
    </dialog>
  );
}

/** Thumbnails reuse only granted tiles. Opening a group never downloads the whole group. */
function PictureStrip(props: { scope: MediaScope; refs: readonly string[]; index: number }) {
  let strip!: HTMLDivElement;
  createEffect(() => {
    const active = strip.children[props.index] as HTMLElement | undefined;
    if (!active) return;
    if (strip.contains(document.activeElement)) active.focus({ preventScroll: true });
    const left = active.offsetLeft - 6, right = left + active.offsetWidth + 12;
    if (left < strip.scrollLeft) strip.scrollLeft = left;
    else if (right > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = right - strip.clientWidth;
  });
  return (
    <div class="media-filmstrip" ref={strip} role="group" aria-label={tr("Images")}>
      <For each={props.refs}>{(href, index) => {
        const tile = () => mediaTile(props.scope, href);
        const src = () => tile()?.state === "ready" && !tile()?.stale && tile()?.token ? mediaUrl(tile()!.token!) : "";
        const [failed, setFailed] = createSignal<string>();
        const name = () => tile()?.name || mediaName(href);
        const selected = () => props.index === index();
        return (
          <button type="button" class="media-thumb" aria-current={selected() ? "true" : undefined} tabIndex={selected() ? 0 : -1}
            title={name()} aria-label={tr("%1 of %2", index() + 1, props.refs.length) + ", " + name()} onClick={() => selectMedia(index())}>
            <Show when={src() !== failed() && src()} keyed fallback={
              <Show when={tile()?.state === "click" || tile()?.state === "error" || failed() || tile()?.stale} fallback={index() + 1}>
                <Icon name={tile()?.state === "click" ? "download" : "triangle-alert"} size={16} />
              </Show>
            }>
              {(url) => <img src={url} alt="" draggable={false} onError={() => setFailed(url)} />}
            </Show>
          </button>
        );
      }}</For>
    </div>
  );
}

export function MediaViewerDialog() {
  return (
    <Show when={mediaSelection()}>
      {(current) => {
        let dialog!: HTMLDialogElement;
        let viewport!: HTMLDivElement;
        const gallery = () => current().refs.length > 1;
        const index = () => current().index;
        const href = () => current().refs[index()];
        const tile = () => mediaTile(current().scope, href());
        const picture = () => mediaViewer()?.kind !== "video";
        const name = () => mediaViewer()?.name || tile()?.name || mediaName(href());
        const title = () => tr("%1 — Zerus", name());
        const [broken, setBroken] = createSignal(false);
        const [loaded, setLoaded] = createSignal(false);
        const [actual, setActual] = createSignal(false);
        const [menu, setMenu] = createSignal<{ x: number; y: number }>();
        const [state, setState] = createSignal<"idle" | "copying" | "copied" | "pathCopied" | "changed" | "failed" | "pathFailed">("idle");
        const ready = () => picture() && !!mediaViewer() && loaded() && !broken() && state() !== "copying";
        let reset: ReturnType<typeof setTimeout> | undefined;
        createEffect(on(current, (item) => {
          clearTimeout(reset);
          setMenu(undefined);
          setBroken(false);
          setLoaded(false);
          setActual(false);
          setState("idle");
          if (viewport) viewport.scrollTop = viewport.scrollLeft = 0;
          // Request just the selected tile under the ordinary automatic preview policy.
          if (!item.file) {
            const cancel = previewMedia(item.scope, item.refs[item.index]);
            if (cancel) onCleanup(cancel);
          }
        }));
        onCleanup(() => clearTimeout(reset));
        const copy = async (what: "image" | "path" = "image") => {
          const file = mediaViewer();
          if (!file || !ready()) return;
          setMenu(undefined);
          clearTimeout(reset);
          if (dialog.querySelector("[data-media-copy]") === document.activeElement) dialog.focus({ preventScroll: true });
          setState("copying");
          try {
            await copyMediaImage(file, what);
            if (mediaViewer() !== file) return;
            setState(what === "path" ? "pathCopied" : "copied");
            reset = setTimeout(() => setState("idle"), 1800);
          } catch (error) {
            if (mediaViewer() === file) setState(error === "changed" ? "changed" : what === "path" ? "pathFailed" : "failed");
          }
        };
        // Some system Edit menus send a copy event directly. Leave selected
        // text alone and consume the key before it can also dispatch copy.
        const shortcut = (e: KeyboardEvent | ClipboardEvent) => {
          if (!picture() || e.defaultPrevented || menu()) return;
          if ("key" in e) {
            if (e.isComposing || e.altKey || e.shiftKey) return;
            if (gallery() && !e.metaKey && !e.ctrlKey) {
              const to = e.key === "ArrowLeft" ? index() - 1 : e.key === "ArrowRight" ? index() + 1
                : e.key === "Home" ? 0 : e.key === "End" ? current().refs.length - 1 : undefined;
              if (to === undefined) return;
              e.preventDefault();
              e.stopPropagation();
              // Moving to a manual download can disable the focused action.
              // Keep subsequent keystrokes inside this modal.
              if (!dialog.querySelector(".media-filmstrip")?.contains(document.activeElement)) dialog.focus({ preventScroll: true });
              selectMedia(to);
              return;
            }
            if (e.metaKey === e.ctrlKey || (e.code !== "KeyC" && e.key.toLowerCase() !== "c")) return;
          }
          const selection = document.getSelection();
          if (selection && !selection.isCollapsed && dialog.contains(selection.anchorNode)) return;
          e.preventDefault();
          e.stopPropagation();
          if (!("repeat" in e && e.repeat)) void copy();
        };
        const previous = document.activeElement;
        onMount(() => { dialog.showModal(); dialog.focus({ preventScroll: true }); });
        onCleanup(() => {
          dialog.close();
          if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
        });
        let touch: Touch | undefined;
        const swipe = (event: TouchEvent) => {
          const start = touch;
          touch = undefined;
          const end = event.changedTouches[0];
          if (!gallery() || actual() || !start || !end || start.identifier !== end.identifier) return;
          const dx = end.clientX - start.clientX;
          if (Math.abs(dx) >= 48 && Math.abs(dx) > Math.abs(end.clientY - start.clientY) * 1.5)
            selectMedia(index() + (dx < 0 ? 1 : -1));
        };
        const step = (direction: -1 | 1) => {
          const label = () => direction < 0 ? tr("Previous image") : tr("Next image");
          const key = direction < 0 ? "ArrowLeft" : "ArrowRight";
          const atEdge = () => index() + direction < 0 || index() + direction >= current().refs.length;
          return <button type="button" class="icon-btn media-step" aria-label={label()} aria-keyshortcuts={key}
            title={label() + (direction < 0 ? " (←)" : " (→)")} aria-disabled={atEdge()} tabIndex={atEdge() ? -1 : 0}
            onClick={() => selectMedia(index() + direction)}>
            <Icon name={direction < 0 ? "chevron-left" : "chevron-right"} size={24} />
          </button>;
        };
        return (
          <dialog class="dlg media-viewer" classList={{ gallery: gallery() }} ref={dialog} aria-label={title()}
            data-kind={mediaViewer()?.kind ?? "image"} onKeyDown={shortcut} onCopy={shortcut}
            onCancel={(event) => { event.preventDefault(); closeMediaViewer(); }}
            onClose={() => { if (dialog.isConnected && !dialog.open) closeMediaViewer(); }}>
            <div class="dlg-head">
              <Icon name={picture() ? "image" : "video"} size={18} class="accent" />
              <div class="media-heading" aria-live="polite" aria-atomic="true">
                <h2 class="ell" title={name()}>{name()}</h2>
                <Show when={gallery()}><span class="media-count tabular">{index() + 1} / {current().refs.length}</span></Show>
              </div>
              <Show when={picture()}>
                <button class="icon-btn media-size" disabled={!loaded() || broken()} aria-pressed={actual()}
                  title={actual() ? tr("Fit") : tr("Actual size")} aria-label={actual() ? tr("Fit") : tr("Actual size")}
                  onClick={() => setActual(!actual())}>{actual() ? <Icon name="maximize-2" size={16} /> : "1:1"}</button>
                <button class="icon-btn" data-media-copy title={tr("Copy image") + " (" + copyChord() + ")"}
                  aria-label={tr("Copy image")} disabled={!ready()} onClick={() => void copy()}>
                  <Icon name={state() === "copied" ? "check" : "copy"} size={16} />
                </button>
              </Show>
              <button class="icon-btn" data-media-external title={tr("Open in default app")} aria-label={tr("Open in default app")}
                disabled={!mediaViewer()} onClick={() => { const file = mediaViewer(); if (file) openMediaExternally(file); }}>
                <Icon name="external-link" size={16} />
              </button>
              <button class="icon-btn media-close" title={tr("Close") + " (Esc)"} aria-label={tr("Close")} onClick={closeMediaViewer}><Icon name="x" size={18} /></button>
            </div>
            <div class="dlg-body media-body">
              <Show when={gallery()}>{step(-1)}</Show>
              <div ref={viewport} class="media-viewport" classList={{ actual: actual() }}
                onTouchStart={e => { touch = e.touches.length === 1 ? e.touches[0] : undefined; }}
                onTouchCancel={() => { touch = undefined; }} onTouchEnd={swipe}>
                <Show when={mediaViewer()} keyed fallback={
                  <div class="media-unavailable" role="status">
                    <Show when={tile() && tile()?.state !== "loading"} fallback={<span class="busy-arc" aria-label={tr("Loading…")} />}>
                      <span>{tile()?.stale ? tr("This picture cannot be shown.") : mediaNote(tile(), current().scope.machine)}</span>
                      <button class="btn" onClick={() => {
                        dialog.focus({ preventScroll: true });
                        downloadSelectedMedia();
                      }}>{tile()?.state === "click" ? tr("Download") : tr("Retry")}</button>
                    </Show>
                  </div>
                }>
                  {(file) => file.kind === "video" ? <Player file={file} /> :
                    <Show when={!broken()} fallback={<div class="media-broken">{tr("This picture cannot be shown.")}</div>}>
                      <img class="media-picture" src={file.url} alt={file.name} draggable={false}
                        onLoad={() => { if (mediaViewer() === file) setLoaded(true); }}
                        onError={() => { if (mediaViewer() === file) { setMenu(undefined); setBroken(true); } }}
                        onDblClick={() => setActual(!actual())}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          if (ready()) setMenu({ x: e.clientX, y: e.clientY });
                        }} />
                    </Show>}
                </Show>
              </div>
              <Show when={gallery()}>{step(1)}</Show>
              <span class="media-copy-status" classList={{ error: state() === "changed" || state() === "failed" || state() === "pathFailed" }} role="status">
                {state() === "copied" ? tr("Copied") : state() === "pathCopied" ? tr("Path copied")
                  : state() === "changed" ? tr("The image changed or is no longer available. Reopen it and try again.")
                  : state() === "failed" ? tr("Could not copy the image.") : state() === "pathFailed" ? tr("Could not copy the path.") : ""}
              </span>
            </div>
            <Show when={gallery()}><PictureStrip scope={current().scope} refs={current().refs} index={index()} /></Show>
            <Show when={menu()} keyed>
              {(point) => <PictureMenu x={point.x} y={point.y} copy={copy} close={() => setMenu(undefined)} />}
            </Show>
          </dialog>
        );
      }}
    </Show>
  );
}
