import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { attachVideo, needsExternalPlayer, previewFrame } from "./activity-video";

const granted = "zerus-file://localhost/media%2F" + "1".repeat(32);
const sample = () => new Response(new Uint8Array([1, 2, 3]), { headers: { "content-type": "video/mp4" } });
const get = vi.fn(async () => sample());
const create = vi.fn((_: Blob) => "blob:clip");
const revoke = vi.fn();
const frame = () => Object.assign(new EventTarget(), {
  src: "", videoWidth: 1600, videoHeight: 900, setAttribute: vi.fn(),
  play: vi.fn(async () => {}), pause: vi.fn(), load: vi.fn(), removeAttribute: vi.fn(), remove: vi.fn(),
}) as unknown as HTMLVideoElement;
const tick = () => new Promise(resolve => setTimeout(resolve, 0));

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal("fetch", get);
  vi.stubGlobal("URL", { createObjectURL: create, revokeObjectURL: revoke });
});
afterEach(() => vi.unstubAllGlobals());

describe("Activity video", () => {
  it("plays the granted bytes with their native MIME type and releases the URL on close", async () => {
    const video = frame(), fail = vi.fn();
    const stop = attachVideo(video, granted, 3, fail);
    expect(video.src).toBe("");
    await tick();
    expect(get).toHaveBeenCalledWith(granted, expect.objectContaining({ credentials: "omit", cache: "no-store" }));
    expect(create.mock.calls[0][0]).toMatchObject({ type: "video/mp4", size: 3 });
    expect(video.src).toBe("blob:clip");
    expect(video.preload).toBe("metadata");
    expect(video.play).not.toHaveBeenCalled();
    video.dispatchEvent(new Event("loadedmetadata"));
    expect(video.play).toHaveBeenCalledOnce();
    stop();
    stop();
    expect(video.pause).toHaveBeenCalledOnce();
    expect(video.removeAttribute).toHaveBeenCalledWith("src");
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:clip");
    expect(fail).not.toHaveBeenCalled();
  });

  it("discards late reads after the viewer is closed", async () => {
    const fail = vi.fn();
    const stop = attachVideo(frame(), granted, 3, fail);
    stop();
    await tick();
    expect(create).not.toHaveBeenCalled();
    expect(fail).not.toHaveBeenCalled();
  });

  it("refuses partial, empty and non-video replies", async () => {
    const fail = vi.fn();
    for (const response of [
      new Response("part", { status: 206, headers: { "content-type": "video/mp4" } }),
      new Response(null, { headers: { "content-type": "video/mp4" } }),
      new Response("wrong", { headers: { "content-type": "text/plain" } }),
    ]) {
      get.mockResolvedValueOnce(response);
      const stop = attachVideo(frame(), granted, 3, fail);
      await tick();
      stop();
    }
    expect(fail).toHaveBeenCalledTimes(3);
    expect(create).not.toHaveBeenCalled();
  });

  it("keeps native range playback for WebView2 and never buffers an oversized file", () => {
    const http = "http://zerus-file.localhost/media%2F" + "2".repeat(32);
    vi.stubGlobal("navigator", { userAgent: "Linux" });
    expect(needsExternalPlayer(granted, 64 * 1024 * 1024)).toBe(false);
    expect(needsExternalPlayer(granted, 64 * 1024 * 1024 + 1)).toBe(true);
    expect(needsExternalPlayer(http, 64 * 1024 * 1024 + 1)).toBe(false);
    vi.stubGlobal("navigator", { userAgent: "Macintosh" });
    expect(needsExternalPlayer(granted, 64 * 1024 * 1024 + 1)).toBe(false);
    const video = frame();
    const stop = attachVideo(video, http, 3, vi.fn());
    expect(video.src).toBe(http);
    stop();
    attachVideo(frame(), granted, 64 * 1024 * 1024 + 1, vi.fn())();
    expect(get).not.toHaveBeenCalled();
  });

  it("mounts one decoder, skips scrolled tiles and retains only a scaled frame", async () => {
    const video = frame(), fail = vi.fn(), drawImage = vi.fn();
    const canvas = { before: vi.fn(), getContext: () => ({ drawImage }) } as unknown as HTMLCanvasElement;
    vi.stubGlobal("document", { createElement: () => video });
    const first = previewFrame(canvas, granted, 3, fail);
    const skipped = previewFrame(canvas, granted, 3, fail);
    const last = previewFrame(canvas, granted, 3, fail);
    skipped();
    expect(canvas.before).toHaveBeenCalledExactlyOnceWith(video);
    await tick();
    expect(video.src).toBe("blob:clip#t=0.1");
    video.dispatchEvent(new Event("loadedmetadata"));
    expect(video.play).not.toHaveBeenCalled();
    video.onloadeddata!(new Event("loadeddata"));
    expect(drawImage).toHaveBeenCalledWith(video, 0, 0, 640, 360);
    expect(video.remove).toHaveBeenCalledOnce();
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:clip");
    expect(get).toHaveBeenCalledTimes(2);
    last();
    first();
    await tick();
    expect(video.remove).toHaveBeenCalledTimes(2);
    expect(create).toHaveBeenCalledOnce();
    expect(fail).not.toHaveBeenCalled();
  });
});
