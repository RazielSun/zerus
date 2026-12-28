// One bounded, plain-text view contract for both desktop and author preview.
export interface Surface {
  title: string;
  rows: { label: string; value: string }[];
  actions: { id: number; label: string }[];
}

const encoder = new TextEncoder();
const invalid = (): never => { throw new Error("Invalid service snapshot."); };

function object(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}

export function serviceText(value: unknown, limit: number) {
  if (typeof value !== "string" || !value.trim() || encoder.encode(value).length > limit ||
      /[\p{Cc}\p{Cs}\p{Bidi_Control}\u2028\u2029]/u.test(value)) return invalid();
  return value;
}

function actionId(value: unknown) {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value <= 0 || value > 0xffff_ffff) return invalid();
  return value;
}

function surface(input: unknown, ids: Set<number>): Surface {
  const { title, rows, actions } = object(input);
  if (!Array.isArray(rows) || rows.length > 12 || !Array.isArray(actions) || actions.length > 4) return invalid();
  const buttons = actions.map(object).map(({ id, label }) => ({ id: actionId(id), label: serviceText(label, 80) }));
  for (const { id } of buttons) {
    if (ids.has(id)) invalid();
    ids.add(id);
  }
  return {
    title: serviceText(title, 80),
    rows: rows.map(object).map(({ label, value }) => ({ label: serviceText(label, 80), value: serviceText(value, 160) })),
    actions: buttons,
  };
}

export function serviceViews(page: unknown, tab: unknown) {
  const ids = new Set<number>();
  return { page: surface(page, ids), tab: surface(tab, ids) };
}
