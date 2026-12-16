import type { Catalog, CatalogList, Item } from "./catalogEditor";

const lists = ["templates", "pipelines", "roles"] as const;
export const catalogKey = (kind: CatalogList, id: unknown) => `${kind}/${id}`;

function references(kind: CatalogList, row: Item): string[] {
  const members = (items: unknown) => (Array.isArray(items) ? items : []).map(item => catalogKey("roles", item?.role));
  if (kind === "templates") return [catalogKey("pipelines", row.default_pipeline), ...members(row.roster)];
  if (kind === "pipelines") return [catalogKey("roles", row.implementer), ...members(row.stages)];
  return [catalogKey("pipelines", row.pipeline)];
}

/** Only person-owned rows can disappear. Restoring an override leaves its
 * built-in ID available, so the walk stops there even inside a cycle. */
export function removalGraph(draft: Catalog, builtin: Catalog) {
  const users = new Map<string, string[]>();
  const entries = lists.flatMap(kind => (draft[kind] ?? []).map(row => {
    const key = catalogKey(kind, row.id);
    for (const ref of references(kind, row)) {
      if (!users.has(ref)) users.set(ref, []);
      users.get(ref)!.push(key);
    }
    return { kind, key, id: String(row.id), name: String(row.name || row.id), restore: !!builtin[kind]?.some(base => base.id === row.id) };
  }));
  const items = new Map(entries.map(entry => [entry.key, entry]));
  function affected(selected: ReadonlySet<string>) {
    const result = new Map<string, string>();
    for (const key of selected) if (items.has(key)) result.set(key, "");
    // Map iteration visits new entries once, including mutual references.
    for (const key of result.keys()) {
      if (items.get(key)!.restore) continue;
      for (const dependent of users.get(key) ?? []) if (!result.has(dependent)) result.set(dependent, items.get(key)!.id);
    }
    return result;
  }
  function without(keys: ReadonlyMap<string, string>, saved: Catalog) {
    const next = { ...draft };
    for (const kind of lists) {
      if (!draft[kind]) continue;
      const kept = draft[kind].filter(row => !keys.has(catalogKey(kind, row.id)));
      if (kept.length || saved[kind]) next[kind] = kept;
      else delete next[kind];
    }
    return next;
  }
  return { entries, affected, without };
}
