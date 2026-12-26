// This lazy module displays the reviewed data shipped with the build. It never
// authorizes a publisher, a signing key, an install or a change to the registry.
import journal from "../../../catalog/publishers.json?raw";
const reviews = import.meta.glob<string>("../../../catalog/*/releases/*/review.json", {
  query: "?raw", import: "default", eager: true,
});

type Pin = { id: string; version: string; digest: string };
type Offer = Pin & { requires: Record<string, number>; permissions: string[] };
type Release = { catalogVersion: string; sha256: string; packages: Offer[]; withdrawn: Pin[] };
type Decision = {
  action: string; actor?: string; subject: string; subjectId: number; reviewers?: string[];
  reason?: string; evidence?: string; source?: string;
};
export type Publisher = {
  namespace: string; owner: string; ownerId: number;
  maintainers: { login: string; id: number }[];
  status: "active" | "frozen" | "retired";
  events: Decision[]; releases: Release[];
};

function check(ok: unknown): asserts ok {
  if (!ok) throw new Error("Invalid publisher directory");
}

function record(value: unknown, ...fields: string[]): asserts value is Record<string, unknown> {
  check(value && typeof value === "object" && !Array.isArray(value));
  if (fields.length) check(Object.keys(value).length === fields.length && fields.every(k => Object.hasOwn(value, k)));
}

function document(text: string): unknown {
  const maxBytes = 256 << 10;
  check(typeof text === "string" && text.length <= maxBytes && new TextEncoder().encode(text).length <= maxBytes);
  const data: unknown = JSON.parse(text);
  // JSON.parse alone collapses duplicate fields and rounds fractional IDs.
  // Read only complete string and number tokens after checking JSON grammar.
  const stack: Set<string>[] = [];
  for (const [token] of text.matchAll(/"(?:\\.|[^"\\])*"\s*:?|[{}[\]]|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g)) {
    if (token === "{" || token === "[") {
      check(stack.length < 4);
      stack.push(new Set());
    } else if (token === "}" || token === "]") {
      stack.pop();
    } else if (token.endsWith(":")) {
      const field: string = JSON.parse(token.slice(0, -1));
      const keys = stack.at(-1);
      check(keys && !keys.has(field));
      keys.add(field);
    } else if (token[0] !== '"') check(/^\d+$/.test(token));
  }
  return data;
}

const label = (name: string) => /^[a-z](?:[a-z0-9-]{0,38}[a-z0-9])?$/.test(name);
const handle = (name: unknown): name is string =>
  typeof name === "string" && name.length <= 39 && /^[a-z0-9](?:-?[a-z0-9])*$/.test(name);
const digest = (value: unknown): value is string => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
function version(value: unknown): value is string {
  if (typeof value !== "string" || value.length > 32) return false;
  const parts = value.split(".");
  return parts.length === 3 && parts.every(n => /^(0|[1-9]\d{0,9})$/.test(n) && Number(n) <= 0xffffffff);
}

function compare(left: string, right: string) {
  const a = left.split(".").map(Number), b = right.split(".").map(Number);
  return a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
}

// Mirror catalog/publishers.py. Registration and releases are independent.
function registry(text: string): Map<string, Publisher> {
  const data = document(text);
  record(data, "schema", "events");
  check(data.schema === 1 && Array.isArray(data.events) && data.events.length > 0 && data.events.length <= 2048);
  const [seed, ...events]: unknown[] = data.events;
  record(seed, "action", "namespace", "owner", "ownerId", "source");
  check(seed.action === "bootstrap" && seed.namespace === "kiln" && seed.owner === "ufna" &&
    seed.ownerId === 271578 && seed.source === "243afbd61f78711f283f1f4997f46d0693edbe40");
  const publishers = new Map<string, Publisher>();
  publishers.set(seed.namespace, {
    namespace: seed.namespace, owner: seed.owner, ownerId: seed.ownerId, status: "active", maintainers: [],
    events: [{ action: seed.action, subject: seed.owner, subjectId: seed.ownerId, source: seed.source }], releases: [],
  });
  for (const event of events) {
    record(event, "namespace", "actor", "subject", "subjectId", "action", "reviewers", "evidence", "reason");
    const { namespace, actor, subject, subjectId, action, reviewers, evidence, reason } = event;
    check(typeof namespace === "string" && label(namespace) && !["review", "studio", "zerus"].includes(namespace));
    check(handle(actor) && handle(subject) && typeof subjectId === "number" && Number.isSafeInteger(subjectId) && subjectId > 0);
    check(typeof evidence === "string" && /^(?:issue|pr):[1-9]\d{0,9}$/.test(evidence));
    check(typeof reason === "string" && reason && reason.trim() === reason && [...reason].length <= 512 &&
      !/[<>\p{C}\p{Z}]/u.test(reason.replaceAll(" ", "")));

    let current = publishers.get(namespace);
    const accounts = new Map(current?.maintainers.map(m => [m.login, m.id]));
    if (current) accounts.set(current.owner, current.ownerId);
    check(accounts.has(subject) ? accounts.get(subject) === subjectId : ![...accounts.values()].includes(subjectId));
    const contested = action === "freeze" && current && actor !== current.owner;
    const min = action === "transfer" || contested ? 2 : 1;
    check(Array.isArray(reviewers) && reviewers.length >= min && reviewers.length <= 16);
    check(reviewers.every((r, i) => handle(r) && (!i || reviewers[i - 1] < r) &&
      !accounts.has(r) && r !== actor && r !== subject));

    if (action === "register") {
      check(!current && actor === subject);
      current = { namespace, owner: subject, ownerId: subjectId, maintainers: [], status: "active", events: [], releases: [] };
      publishers.set(namespace, current);
    } else {
      check(current && current.status !== "retired");
      const owner = current.owner;
      check(actor === owner || contested || (action === "revoke" && actor === subject));
      if (action === "grant" && current.status === "active" && !accounts.has(subject)) {
        current.maintainers.push({ login: subject, id: subjectId });
      } else if (action === "revoke" && subject !== owner && accounts.has(subject)) {
        current.maintainers = current.maintainers.filter(m => m.login !== subject);
      } else if (action === "transfer" && subject !== owner) {
        current.owner = subject;
        current.ownerId = subjectId;
        current.maintainers = [];
      } else if (action === "freeze" && subject === owner && current.status === "active") {
        current.status = "frozen";
      } else if (action === "reinstate" && subject === owner && current.status === "frozen") {
        current.status = "active";
      } else if (action === "retire" && subject === owner && current.status === "active") {
        current.status = "retired";
        current.maintainers = [];
      } else check(false);
    }
    current.events.push({ action, actor, subject, subjectId, evidence, reason, reviewers });
  }
  return publishers;
}

function pin(row: Record<string, unknown>, namespace: string): Pin {
  const { id, version: number, digest: hash } = row;
  check(typeof id === "string" && id.length <= 96 && id.startsWith(namespace + ".") && id.split(".").every(label));
  check(version(number) && digest(hash));
  return { id, version: number, digest: hash };
}

// Preserve the major-qualified API names, including versions newer than this host.
function api(name: unknown): name is string {
  if (typeof name !== "string" || name.length > 96) return false;
  const [id, major, ...extra] = name.split("/");
  return !extra.length && id.includes(".") && id.split(".").every(label) && /^[1-9]\d{0,4}$/.test(major) && Number(major) <= 65535;
}

function offer(row: unknown, namespace: string): Offer {
  record(row, "id", "version", "digest", "requires", "permissions");
  const { requires, permissions } = row;
  record(requires);
  const slots = Object.entries(requires);
  check(slots.length > 0 && slots.length <= 4);
  const bounds: Record<string, number> = {};
  for (const [slot, minor] of slots) {
    check(api(slot) && typeof minor === "number" && Number.isInteger(minor) && minor >= 0 && minor <= 65535);
    bounds[slot] = minor;
  }
  check(Array.isArray(permissions) && permissions.length > 0 && permissions.length <= 4 &&
    permissions.every(api) && new Set(permissions).size === permissions.length);
  return { ...pin(row, namespace), requires: bounds, permissions };
}

function addRelease(publishers: Map<string, Publisher>, path: string, text: string) {
  const data = document(text);
  record(data, "schema", "namespace", "catalogVersion", "sha256", "packages", "withdrawn");
  const { namespace, catalogVersion, sha256, packages, withdrawn } = data;
  check(data.schema === 1 && typeof namespace === "string" && version(catalogVersion) && digest(sha256));
  const owner = publishers.get(namespace);
  check(owner && path === `../../../catalog/${namespace}/releases/${catalogVersion}/review.json`);
  check(Array.isArray(packages) && Array.isArray(withdrawn) && packages.length <= 16 &&
    withdrawn.length <= 32 && packages.length + withdrawn.length > 0);
  owner.releases.push({
    catalogVersion, sha256, packages: packages.map(row => offer(row, namespace)),
    withdrawn: withdrawn.map((row: unknown) => {
      record(row, "id", "version", "digest");
      return pin(row, namespace);
    }),
  });
}

function checkHistory(releases: Release[]) {
  const digests = new Map<string, string>(), identities = new Map<string, string>();
  let previous = new Map<string, Offer>(), bans = new Set<string>();
  releases.sort((a, b) => compare(a.catalogVersion, b.catalogVersion));
  for (const { packages, withdrawn } of releases) {
    const seen = new Set<string>();
    for (const { id, version, digest } of [...packages, ...withdrawn]) {
      const key = id + "@" + version;
      check(!seen.has(key) && (!digests.has(key) || digests.get(key) === digest) &&
        (!identities.has(digest) || identities.get(digest) === key));
      seen.add(key);
      digests.set(key, digest);
      identities.set(digest, key);
    }
    const active = new Map(packages.map(p => [p.id, p]));
    const retired = new Set(withdrawn.map(p => p.digest));
    check(active.size === packages.length);
    for (const [id, old] of previous) {
      const next = active.get(id);
      if (!next) check(retired.has(old.digest));
      else if (old.version === next.version) check(JSON.stringify(old) === JSON.stringify(next));
      else check(compare(old.version, next.version) < 0);
    }
    for (const ban of bans) check(retired.has(ban));
    for (const row of withdrawn) {
      const next = active.get(row.id);
      check(!next || compare(row.version, next.version) < 0);
    }
    previous = active;
    bans = retired;
  }
  releases.reverse();
}

export function parsePublisherDirectory(text: string, files: Record<string, string>): Publisher[] {
  const publishers = registry(text);
  const entries = Object.entries(files);
  // Bound the synchronous work across all releases, in addition to the
  // repository's individual 256 KiB document limits.
  check(entries.length <= 8192);
  let remaining = 8 << 20;
  for (const [path, raw] of entries) {
    remaining -= raw.length;
    check(remaining >= 0);
    addRelease(publishers, path, raw);
  }
  for (const publisher of publishers.values()) {
    publisher.events.reverse();
    publisher.maintainers.sort((a, b) => a.login.localeCompare(b.login, "en"));
    checkHistory(publisher.releases);
  }
  return [...publishers.values()].sort((a, b) => a.namespace.localeCompare(b.namespace, "en"));
}

export function publisherDirectory(): Publisher[] {
  return parsePublisherDirectory(journal, reviews);
}
