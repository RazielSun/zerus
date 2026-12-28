import { serviceViews, serviceText, type Surface } from "../serviceViews";

export interface Snapshot {
  revision: number;
  page: Surface;
  tab: Surface;
  message?: string;
  enabled?: boolean;
  admitted?: boolean;
}

const invalid = (): never => { throw new Error("Open a service snapshot or an array of up to 128 snapshots."); };

function object(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}

export async function snapshots(file: File): Promise<Snapshot[]> {
  if (file.size > 1024 * 1024) throw new Error("Open a JSON file up to 1 MiB.");
  const source = await file.text();
  let data: unknown;
  try { data = JSON.parse(source); } catch { return invalid(); }
  const frames = Array.isArray(data) ? data : [data];
  if (!frames.length || frames.length > 128) invalid();
  return frames.map(object).map(({ revision, page, tab, pending, enabled, admitted }) => {
    if ((enabled !== undefined && typeof enabled !== "boolean") ||
        (admitted !== undefined && typeof admitted !== "boolean")) return invalid();
    if (typeof revision !== "number" || !Number.isSafeInteger(revision) || revision < 0) return invalid();
    return {
      revision, enabled, admitted, ...serviceViews(page, tab),
      message: pending == null ? undefined : serviceText(object(pending).text, 512),
    };
  });
}
