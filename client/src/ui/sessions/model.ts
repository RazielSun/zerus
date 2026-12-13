import { countBlocks, countRow } from "../../store/countBlocks";
import { groupRows, type Row } from "./group-rows";
import { teams } from "../../store/teams";
import { agentTeamIndex, agentTeamProjects } from "./agent-teams";
export { groupRows, withContainers, endedParent, type Row, type ListInput, type Container } from "./group-rows";
import { $TRACK, createMemo, createSignal, untrack } from "solid-js";
import { unwrap } from "solid-js/store";
import { archive, archiveRows, fleetComputers } from "../../store/archive";
import { catalog, computerConnected, computerFresh, hasDraftKey, orderedRows } from "../../store/catalog";
import { machineCards } from "../../store/machines";
import { archiveMachineChoices, archiveProjectChoices } from "./archive-filters";
import { defaultProject, grouping, groups } from "../../store/organization";
import { stateFilter, listedByFilter, type StateFilter, search,machineFilter, projectFilter, accountFilter, folderFilter, expandedChildren, compactRows, compactSection, selected, selectedKey, subagentOpen } from "../../store/ui";
import { teamCollapsed, teamExpanded } from "../../store/teamCollapse";
import { favorite } from "../../store/favorites";
import { compileScopes, scopeCounts } from "./scope-filters";
import { withCreations } from "../../store/creations";
import { countedAttention, isWorking } from "../../store/attention";
import { followedFor } from "../../store/actions";
import { flag } from "../../store/settings";
import { rosterFor } from "./subagents";
import type { Session } from "./types";

export { rowHeight, ROW_HEIGHT } from "./list-layout";

export function sessionMatchesSearch(s: Session, q: string): boolean {
  if (!q) return true;
  const needle = q.toLowerCase();
  return s.name.toLowerCase().includes(needle) || s.title.toLowerCase().includes(needle) || s.summary.toLowerCase().includes(needle)
    || s.machine.toLowerCase().includes(needle) || (s.branch ?? "").toLowerCase().includes(needle);
}

/**
 * Each project's rows in list order: by rank, ties in arrival order (the
 * sort is stable); a row without an assignment is in `fallback`. It reads
 * only row ids and assignments, so a status upsert does not run it again.
 */
export function groupMembers(order: readonly string[], rows: Record<string, Session>,
                             assigned: Record<string, { group: string; rank: number } | undefined>, fallback: string): Map<string, Session[]> {
  const map = new Map<string, Session[]>();
  const lastRank = new Map<string, number>();
  const unsorted = new Set<string>();
  const rank = (key: string) => assigned[key]?.rank ?? Number.MAX_SAFE_INTEGER;
  for (const id of order) {
    const s = rows[id];
    if (!s) continue;
    const a = assigned[id];
    const group = a?.group ?? fallback;
    const value = a?.rank ?? Number.MAX_SAFE_INTEGER;
    if (value < (lastRank.get(group) ?? -Infinity)) unsorted.add(group);
    lastRank.set(group, value);
    const list = map.get(group);
    if (list) list.push(s);
    else map.set(group, [s]);
  }
  for (const group of unsorted) map.get(group)!.sort((x, y) => rank(x.key) - rank(y.key));
  return map;
}

/** The window's online state of a row (Qt's `entry.online`). */
const online = (s: Session) => computerFresh(s.computer);
const projectOf = (s: Session) => (s as { group?: string }).group ?? groups[s.key]?.group ?? defaultProject();
const scopes = () => ({ machines: machineFilter(), projects: projectFilter(), accounts: accountFilter(), folder: folderFilter() });
const scoped = createMemo(() => compileScopes(scopes()));

/** The list's rows by project, from the row ids and the assignments only. */
export const membersByGroup = createMemo(() => {
  // applyGrouping replaces or deletes whole assignments. Subscribe once to
  // those writes and once to membership, not to every rank and row key.
  Reflect.get(groups, $TRACK);
  const order = unwrap(catalog.order), fallback = defaultProject();
  return untrack(() => groupMembers(order, catalog.rows, unwrap(groups), fallback));
});

/**
 * A live row of state tab `f` before the text search: the one rule the list and
 * every tab count share (zerus-sa9qn.18), so each tab lists exactly what its
 * count counts. The machine scope is part of `scoped`.
 */
export const inStateTab = (s: Session, f: StateFilter) => listedByFilter(s, f) && scoped()(s, projectOf(s));

/** Whether the filters list an owner once its collapsed project is revealed. */
export function listedSessionIgnoringCollapse(id: string): boolean {
  if (stateFilter() === "archived") return false;
  const s = catalog.rows[id];
  return !!s && listedByFilter(s, stateFilter()) && sessionMatchesSearch(s, search().trim())
    && compileScopes(scopes())(s, groups[id]?.group ?? defaultProject());
}

/**
 * Each listed row by its computer's machine UUID and durable session ID, and
 * by conversation for a parent an older hgs listed without one (spec 1.4).
 * Rebuilt with the catalog in one pass; names never match.
 */
export function parentIndex(rows: Iterable<Session>, machineOf: (computer: string) => string | undefined) {
  const bySession = new Map<string, string>(), byConversation = new Map<string, Session>();
  for (const s of rows) {
    const machine = machineOf(s.computer);
    if (!machine) continue;
    if (s.sessionId) bySession.set(`${machine}\n${s.sessionId}`, s.key);
    if (s.conversationId) byConversation.set(`${machine}\n${s.conversationId}`, s);
  }
  return (s: Session): string | undefined => {
    const p = s.parent;
    if (!p) return undefined;
    const found = p.session_id ? bySession.get(`${p.machine}\n${p.session_id}`) : undefined;
    if (found) return found;
    const old = p.conversation_id ? byConversation.get(`${p.machine}\n${p.conversation_id}`) : undefined;
    // An identified link only falls back to a parent row that lists no session ID.
    return old && (!p.session_id || !old.sessionId) ? old.key : undefined;
  };
}
// A plain list needs neither a parent index nor subscriptions to missing
// links and rosters on every card. Reuse the counter subscriptions. A
// status delta checks only its block, and leaves the structural flag stable.
// A nonempty array's nested changes are tracked by the normal roster path.
function relationFlags(rows: readonly Session[]) {
  const counts = countBlocks(rows, block => {
    let parents = 0, rosters = 0;
    for (const row of block) {
      const s = countRow(row);
      if (s.parent) parents++;
      if (s.subagents) rosters++;
    }
    return { parents, rosters };
  });
  return {
    parents: createMemo(() => counts().parents > 0),
    flat: createMemo(() => !counts().parents && !counts().rosters),
  };
}
const relations = createMemo(() => new Map(Array.from(membersByGroup(), ([id, rows]) => [id, relationFlags(rows)])));
export const hasParents = createMemo(() => {
  for (const group of relations().values()) if (group.parents()) return true;
  return false;
});
/** A listed row's parent key: set only when its parent row is listed too (a child session). */
export const parentKeyOf = createMemo(() => hasParents()
  ? parentIndex(orderedRows(), (computer) => machineCards[computer]?.machine_id)
  : () => undefined);

export const [hiddenFormerParentKey, setHiddenFormerParentKey] = createSignal<string>();

// Selecting an ordinary card changes focus only. The structural list
// needs the selection when it can reveal a child or replace its roster.
const rosterSelection = createMemo(() => {
  const key = selectedKey();
  if (!key || !catalog.rows[key]) return undefined;
  return subagentOpen() || catalog.rows[key].subagents?.length || followedFor(key).value?.subagents
    ? key : undefined;
});

/** The live list's inputs: the filters, grouping and row state the list reads. */
function listScope(byProject = false) {
  const f = stateFilter();
  const rosterKey = rosterSelection();
  const q = search().trim();
  const hosts = machineFilter();
  const agentTeams = agentTeamIndex(teams.available(), teams.listed(), teams.team(), orderedRows(), (s) => machineCards[s.computer]?.machine_id);
  // Team placement can depend on the project selection. Ordinary groups
  // are independent and can be filtered after their cards have been built.
  const independent = byProject && !agentTeams.size && grouping().loaded && grouping().headers.length > 1;
  const projects = independent ? [] : projectFilter();
  const matches = compileScopes({ machines: hosts, projects, accounts: accountFilter(), folder: folderFilter() });
  const visible = (s: Session) => listedByFilter(s, f) && matches(s, projects.length ? projectOf(s) : "") && sessionMatchesSearch(s, q);
  return {
    independent, agentTeams, grouping: grouping(), members: agentTeamProjects(membersByGroup(), agentTeams, visible, projects), visible, online, projects,
    connected: (s: Session) => computerConnected(s.computer),
    expanded: (k: string) => !!expandedChildren[k], compact: (k: string) => !!compactRows[k], filter: f, hosts, query: q,
    accounts: accountFilter(), folder: folderFilter(),
    includeCompleted: flag("workspace/showCompletedSubagents"),
    selected: rosterKey ? { key: rosterKey, subagent: subagentOpen(), conversation: selected()?.conversationId } : undefined,
    roster: (s: Session) => s.key === rosterKey ? rosterFor(s, followedFor(s.key).value) : s.subagents ?? [],
    childDraft: (s: Session, child: { id: string }) => hasDraftKey(`${s.computer}\n${s.name}\n${s.conversationId ?? ""}\n${child.id}`),
    parentKey: parentKeyOf(), projectOf: (key: string) => groups[key]?.group, teamCollapsed, teamExpanded, favorite,
    containers: true, hiddenFormerParentKey: hiddenFormerParentKey(), machineOf: (s: Session) => machineCards[s.computer]?.machine_id,
  };
}

// Compact height is independent of membership, tree order and counters.
// Keep its measured blocks small even for a single very large project.
function listSection(build: () => Row[]) {
  const rows = createMemo(build);
  const blocks = createMemo(() => {
    const all = rows(), parts = [];
    for (let start = 0; start < all.length; start += 256) {
      const part = all.length <= 256 ? all : all.slice(start, start + 256);
      parts.push(createMemo(() => {
        const compact = compactSection();
        let changed: Row[] | undefined;
        for (let i = 0; i < part.length; i++) {
          const row = part[i];
          if (row.type === "card" && compact(row.id)) {
            changed ??= part.slice();
            changed[i] = { ...row, compactRow: true };
          }
        }
        return changed ?? part;
      }));
    }
    return parts;
  });
  const summary = createMemo(() => countBlocks(rows(), part => summarize(part, online)));
  return { parts: () => blocks().map(part => part()), summary };
}

// Own one computation per project so changing selection can reuse the
// ordered cards, including their parent chains and child rows.
const sections = createMemo(() => {
  if (stateFilter() === "archived") return undefined;
  const scope = listScope(true);
  const input = { ...scope, headerCounts: countBlocks, compact: () => false };
  const plain = !scope.selected && !scope.agentTeams.size;
  if (!scope.independent) return { scope, single: listSection(() => {
    const flat = plain && Array.from(relations().values()).every(group => group.flat());
    return groupRows({ ...input, flat });
  }) };
  const groups = scope.grouping.headers.map(header => {
    const section = listSection(() => groupRows({
      ...input, flat: plain && relations().get(header.id)?.flat(),
      grouping: { ...scope.grouping, headers: [header] }, forceHeader: true,
    }));
    return { id: header.id, ...section };
  });
  // A filter switch leaves the projects intact. Reuse one complete ordering
  // until a section changes, even if the change arrives while filtered.
  const all = createMemo(() => combinedRows(groups.flatMap(group => group.parts())));
  return { scope, groups, all };
});

function combinedRows(parts: Row[][]) {
  let joined: Row[] | undefined;
  return { parts, rows() {
    if (!joined) {
      joined = [];
      for (const part of parts) for (const row of part) joined.push(row);
    }
    return joined;
  } };
}

const visibleList = createMemo(() => {
  const model = sections();
  if (!model) return { rows: archiveRows() };
  if (model.single) {
    const combined = combinedRows(model.single.parts());
    const out = combined.rows();
    const rows = withCreations(out, model.scope);
    return rows === out ? { rows, groups: [model.single], parts: combined.parts } : { rows };
  }
  const projects = projectFilter();
  const wanted = new Set(projects);
  const groups = wanted.size ? model.groups.filter(group => wanted.has(group.id)) : model.groups;
  const combined = wanted.size ? combinedRows(groups.flatMap(group => group.parts())) : model.all();
  const out = combined.rows();
  const rows = withCreations(out, { ...model.scope, projects });
  // An adopted creation can temporarily add a card outside the filters.
  return rows === out ? { rows, groups, parts: combined.parts } : { rows };
});
export const listRows = createMemo(() => visibleList().rows);

/** Preserve project boundaries for layout. Archives, team placement and
 * temporary creation rows can have their own order, so use their exact list. */
export function listParts(rows: Row[]): Row[][] {
  const view = visibleList();
  return view.rows === rows && view.parts ? view.parts : [rows];
}

/**
 * The live list's rows with every project and parent team open: the logical
 * order that attention navigation searches, including the sessions a
 * collapsed project or team hides, each child still under its parent
 * (window-commands.ts). Computed on demand, never kept.
 */
export function rowsAllOpen(): Row[] {
  if (stateFilter() === "archived") return [];
  const scope = listScope();
  const grouping = { ...scope.grouping, headers: scope.grouping.headers.map((header) => ({ ...header, collapsed: false })) };
  return groupRows({ ...scope, grouping, teamCollapsed: () => false });
}

/** The list footer's counts of the cards shown (SessionsWindowRows.cpp:468-474). */
export function summarize(rows: readonly Row[], up: (s: Session) => boolean) {
  let shown = 0, working = 0, attention = 0;
  for (const r of rows) {
    if (r.type !== "card") continue;
    shown++;
    const s = countRow(r.session);
    if (isWorking(s, up(s))) working++;
    if (countedAttention(s, up(s))) attention++;
  }
  return { shown, working, attention };
}

const summaryParts = createMemo(() => {
  const { rows, groups } = visibleList();
  if (!groups) return countBlocks(rows, part => summarize(part, online));
  return createMemo(() => {
    const total = { shown: 0, working: 0, attention: 0 };
    for (const group of groups) {
      const part = group.summary()();
      total.shown += part.shown;
      total.working += part.working;
      total.attention += part.attention;
    }
    return total;
  });
});
export const shownSummary = createMemo(() => summaryParts()());

// A project filter selects existing totals. Its own picker still counts every
// project, while the two other pickers follow the project selection.
const otherScopes = createMemo(() => ({
  machines: machineFilter(), projects: [], accounts: accountFilter(), folder: folderFilter(),
}));
const matchesOtherScopes = createMemo(() => compileScopes(otherScopes()));
function tabCounts(rows: readonly Session[]) {
  let all = 0, active = 0, attention = 0, working = 0, paused = 0;
  const inScope = matchesOtherScopes();
  for (const row of rows) {
    const s = countRow(row);
    if (!inScope(s, "")) continue;
    all++;
    if (listedByFilter(s, "active")) active++;
    if (listedByFilter(s, "attention")) attention++;
    if (isWorking(s, online(s))) working++;
    if (listedByFilter(s, "paused")) paused++;
  }
  return { all, active, attention, working, paused };
}

function sameCounts(a: Map<string, number>, b: Map<string, number>) {
  if (a.size !== b.size) return false;
  for (const [key, count] of a) if (b.get(key) !== count) return false;
  return true;
}

// Reuse the row subscriptions held by the other counts instead of
// observing each account field of every session. Bound recomputation in
// a single large project as well as many small ones.
function choiceBlocks(id: string, rows: readonly Session[]) {
  const parts = [];
  for (let start = 0; start < rows.length; start += 64) {
    const part = rows.slice(start, start + 64);
    parts.push(createMemo(() => {
      const filter = stateFilter();
      return scopeCounts(part.map(countRow), () => id, otherScopes(), s => listedByFilter(s, filter));
    }, undefined, {
      // A heartbeat rarely changes a choice. Leave the other blocks and
      // the chooser totals alone when this block still counts the same.
      equals: (a, b) => sameCounts(a.machine, b.machine) && sameCounts(a.project, b.project) && sameCounts(a.account, b.account),
    }));
  }
  return parts;
}

const perProject = createMemo(() => Array.from(membersByGroup(), ([id, rows]) => ({
  id,
  tabs: countBlocks(rows, tabCounts),
  choices: choiceBlocks(id, rows),
})));
const selectedProjects = createMemo(() => new Set(projectFilter()));

function sumTabs(wanted?: Set<string>) {
  const total = { all: 0, active: 0, attention: 0, working: 0, paused: 0 };
  for (const group of perProject()) {
    if (wanted && !wanted.has(group.id)) continue;
    const part = group.tabs();
    total.all += part.all;
    total.active += part.active;
    total.attention += part.attention;
    total.working += part.working;
    total.paused += part.paused;
  }
  return total;
}

const allTabs = createMemo(() => sumTabs());
export const filterCounts = createMemo(() => selectedProjects().size ? sumTabs(selectedProjects()) : allTabs());

// Keep the all-project totals across filter toggles. Selected counts visit
// only the requested projects' blocks, preserving first-seen machine order.
function sumChoices(wanted?: Set<string>) {
  const machine = new Map<string, number>(), project = new Map<string, number>(), account = new Map<string, number>();
  for (const group of perProject()) {
    if (wanted && !wanted.has(group.id)) continue;
    for (const choices of group.choices) {
      const part = choices();
      const count = part.project.get(group.id);
      if (count) project.set(group.id, (project.get(group.id) ?? 0) + count);
      for (const [key, value] of part.machine) machine.set(key, (machine.get(key) ?? 0) + value);
      for (const [key, value] of part.account) account.set(key, (account.get(key) ?? 0) + value);
    }
  }
  return { machine, project, account };
}
const allChoices = createMemo(() => sumChoices());
export const pickerCounts = createMemo(() => {
  if (stateFilter() === "archived") {
    return scopeCounts(archive.rows(), projectOf, scopes(), s => archive.includes((s as { archivedAt?: number }).archivedAt ?? 0));
  }
  const wanted = selectedProjects();
  if (!wanted.size) return allChoices();
  const { machine, account } = sumChoices(wanted);
  return { machine, account, project: allChoices().project };
});

/** Machines with their session counts, in first-seen order (the machine filter's choices). */
const fleet = createMemo(() => fleetComputers(catalog.computers, orderedRows(), machineCards));
export const machineChoices = createMemo(() => archiveMachineChoices(fleet(), pickerCounts().machine));

/** Projects with members and their member counts, in the organization's order (the project filter's choices, by id). */
export const projectChoices = createMemo(() => {
  const g = grouping();
  return archiveProjectChoices(g, pickerCounts().project, projectFilter());
});
