// Dev-only reader. Retain the visible projection, never tokens or private state.
export interface Surface {
  title: string;
  rows: { label: string; value: string }[];
  actions: { id: number; label: string }[];
}

export interface Snapshot {
  revision: number;
  page: Surface;
  tab: Surface;
  message?: string;
  enabled?: boolean;
  admitted?: boolean;
}

const encoder = new TextEncoder();
const invalid = (): never => { throw new Error("Open a service snapshot or an array of up to 128 snapshots."); };

function object(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}

function text(value: unknown, limit: number) {
  if (typeof value !== "string" || !value.trim() || encoder.encode(value).length > limit ||
      /[\p{Cc}\p{Cs}\p{Bidi_Control}\u2028\u2029]/u.test(value)) return invalid();
  return value;
}

function number(value: unknown, limit = Number.MAX_SAFE_INTEGER) {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0 || value > limit) return invalid();
  return value;
}

function surface(input: unknown, ids: Set<number>): Surface {
  const { title, rows, actions } = object(input);
  if (!Array.isArray(rows) || rows.length > 12 || !Array.isArray(actions) || actions.length > 4) return invalid();
  const buttons = actions.map(object).map(({ id, label }) => ({ id: number(id, 0xffff_ffff), label: text(label, 80) }));
  for (const { id } of buttons) {
    if (!id || ids.has(id)) invalid();
    ids.add(id);
  }
  return {
    title: text(title, 80),
    rows: rows.map(object).map(({ label, value }) => ({ label: text(label, 80), value: text(value, 160) })),
    actions: buttons,
  };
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
    const ids = new Set<number>();
    return {
      revision: number(revision), enabled, admitted, page: surface(page, ids), tab: surface(tab, ids),
      message: pending == null ? undefined : text(object(pending).text, 512),
    };
  });
}
