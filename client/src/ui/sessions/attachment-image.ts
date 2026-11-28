import { createSignal } from "solid-js";
import type { ImageSize } from "../../types";

export function imageSize(value: unknown): ImageSize | undefined {
  if (!value || typeof value !== "object") return;
  const { width, height } = value as ImageSize;
  if (Number.isSafeInteger(width) && Number.isSafeInteger(height) && width > 0 && height > 0 && width * height <= 64_000_000) return { width, height };
}

/** Keep Qt's 96×64 cell; the image's final fitted box is known before decode. */
export function fittedImage(size: ImageSize | undefined) {
  if (!size) return { width: "96px", height: "64px" };
  const scale = Math.min(1, 96 / size.width, 64 / size.height);
  return { width: `${size.width * scale}px`, height: `${size.height * scale}px` };
}

/** Mount each guarded source itself, rather than decoding a separate image
 * before mounting another. Keep a working source and fall back on a real error. */
export function createImageHandoff() {
  const [url, setUrl] = createSignal<string>();
  const sources: string[] = [];
  const failed = new Set<string>();
  const offer = (value: string | undefined) => {
    if (!value) return;
    if (!sources.includes(value)) sources.push(value);
    failed.delete(value);
    if (!url()) setUrl(value);
  };
  return {
    url,
    reset() {
      sources.length = 0;
      failed.clear();
      setUrl(undefined);
    },
    local: offer,
    remote: offer,
    broken(value: string, current: () => boolean): boolean {
      if (url() !== value || !current()) return false;
      failed.add(value);
      setUrl(sources.find(source => source !== value && !failed.has(source)));
      return true;
    },
  };
}
