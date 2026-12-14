import { snapshot, type Fact, type Names, type Page, type Query, type Label } from "./report";
const facts: Fact[] = [];
const names: Names = { session: new Map(), account: new Map(), project: new Map(), machine: "" };
const pending = { session: new Set<string>(), account: new Set<string>() };
import { reference } from "./reference";
let salt = "";
const query = snapshot(facts, names);
async function resolve(k: "session" | "account", labels: Label[]) {
  if (!pending[k].size) return;
  const domain = k === "session" ? "session" : "profile";
  await Promise.all(
    labels.map(async (l) => {
      const id = await reference(salt, domain, l.agent || "", l.id);
      if (pending[k].delete(id)) names[k].set(id, { ...l, id });
    }),
  );
}
type Message = {
  page?: string;
  machine?: string;
  accounts?: Label[];
  sessions?: Label[];
  projects?: Label[];
  query?: Query;
  seq: number;
};
self.onmessage = async ({ data }: MessageEvent<Message>) => {
  try {
    if (data.page) {
      const page: Page = JSON.parse(data.page);
      if (page.rows.length > 1024 || facts.length + page.rows.length > 65536) throw Error();
      salt = page.salt ?? "";
      for (const row of page.rows) {
        if (!Array.isArray(row) || row.length !== 11) throw Error();
        pending.session.add(row[2]);
        if (row[3]) pending.account.add(row[3]);
        facts.push(row);
      }
      const { rows: _, ...meta } = page;
      self.postMessage({ meta, remaining: pending.session.size });
    } else if (data.query) {
      self.postMessage({ seq: data.seq, result: query(data.query) });
    } else {
      if (data.machine) names.machine = data.machine;
      for (const p of data.projects ?? []) names.project.set(p.id, p);
      if (data.accounts) await resolve("account", data.accounts);
      if (data.sessions) await resolve("session", data.sessions);
      self.postMessage({ remaining: pending.session.size });
    }
  } catch {
    self.postMessage({ failed: true });
  }
};
