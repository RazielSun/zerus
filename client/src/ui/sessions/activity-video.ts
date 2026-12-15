import { MEDIA_TILE } from "./media";

// Keep in step with MEDIA_WHOLE in composer/files.rs. The native handler
// checks the actual file and MIME type again, even if the file changed.
const MAX_VIDEO_BYTES = 64 * 1024 * 1024;

/** WebKitGTK cannot stream a custom scheme when a Blob would exceed the limit. */
export const needsExternalPlayer = (url: string, size: number) =>
  size > MAX_VIDEO_BYTES && url.startsWith("zerus-file:") && /Linux/.test(navigator.userAgent);

async function readVideo(url: string, signal: AbortSignal) {
  const response = await fetch(url, { signal, credentials: "omit", cache: "no-store" });
  if (response.status !== 200 || !response.headers.get("content-type")?.startsWith("video/")) {
    throw new Error("Video unavailable");
  }
  const blob = await response.blob();
  if (!blob.size || blob.size > MAX_VIDEO_BYTES) throw new Error("Invalid video size");
  return blob;
}

/** WebKitGTK can fetch a granted zerus-file URL but refuses it as a
 * <video> source. Give the decoder a temporary Blob, as for recordings.
 * WebView2 has an HTTP origin and can keep streaming ranges directly.
 * Never buffer a large, manually opened video in the renderer. */
export function attachVideo(video: HTMLVideoElement, url: string, size: number, failed: () => void, poster = false) {
  const controller = new AbortController();
  let objectUrl = "";
  const start = (src: string) => { video.src = poster ? src + "#t=0.1" : src; };
  // Autoplay forces preload=auto. WebKitGTK's 2 MiB GStreamer ring
  // buffer can then lose the MP4 header. Start after metadata instead.
  video.preload = "metadata";
  if (!poster) {
    video.addEventListener("loadedmetadata", () => {
      // If the webview requires a user gesture the Play button stays usable.
      void video.play().catch(() => {});
    }, { once: true, signal: controller.signal });
  }
  video.onerror = failed;
  if (size > MAX_VIDEO_BYTES || !url.startsWith("zerus-file:")) {
    start(url);
  } else {
    void readVideo(url, controller.signal).then(blob => {
      if (controller.signal.aborted) return;
      objectUrl = URL.createObjectURL(blob);
      start(objectUrl);
    }).catch(() => { if (!controller.signal.aborted) failed(); });
  }
  return () => {
    if (controller.signal.aborted) return;
    controller.abort();
    video.onerror = null;
    video.pause();
    video.removeAttribute("src");
    video.load();
    if (objectUrl) URL.revokeObjectURL(objectUrl);
  };
}

// Decode one visible tile at a time. Only its scaled frame lives on after
// capture. Opening the player never waits for the thumbnail queue.
const waiting = new Set<() => void>();
let decoding = false;
function nextFrame() {
  if (decoding) return;
  const next = waiting.values().next().value;
  if (!next) return;
  waiting.delete(next);
  decoding = true;
  next();
}

export function previewFrame(canvas: HTMLCanvasElement, url: string, size: number, failed: () => void) {
  let cancel: (() => void) | undefined;
  const start = () => {
    const video = document.createElement("video");
    video.muted = true;
    video.playsInline = true;
    // WebKitGTK fires loadeddata for detached or display:none videos but
    // draws transparent pixels. Keep a render box until the frame is copied.
    video.setAttribute("aria-hidden", "true");
    canvas.before(video);
    const finish = (error = false) => {
      if (!cancel) return;
      cancel = undefined;
      clearTimeout(timer);
      video.onloadeddata = null;
      detach();
      video.remove();
      decoding = false;
      if (error) failed();
      nextFrame();
    };
    cancel = () => finish();
    const timer = setTimeout(() => finish(true), 15_000);
    video.onloadeddata = () => {
      try {
        const { videoWidth: w, videoHeight: h } = video;
        const ctx = canvas.getContext("2d");
        if (!ctx || !w || !h) return finish(true);
        const scale = Math.min(1, MEDIA_TILE.width * 2 / w, MEDIA_TILE.height * 2 / h);
        canvas.width = Math.max(1, Math.round(w * scale));
        canvas.height = Math.max(1, Math.round(h * scale));
        ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      } catch {
        return finish(true);
      }
      finish();
    };
    const detach = attachVideo(video, url, size, () => finish(true), true);
  };
  waiting.add(start);
  nextFrame();
  return () => {
    waiting.delete(start);
    cancel?.();
  };
}
