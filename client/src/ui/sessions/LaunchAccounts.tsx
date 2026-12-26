import { For, Show, createEffect, createMemo, createSignal, on, type Accessor, type JSX } from "solid-js";
import { providerName } from "../../extensions/providerPresentation";
import { tr } from "../../i18n";
import type { NewSessionState } from "../../store/newSession";
import { trText } from "../../text";
import { Icon } from "../lib/icons";
import { composing } from "../lib/keys";
import { AccountGlyph, AccountPicker } from "./AccountPicker";
import { LaunchPanel, LaunchSearch } from "./LaunchPanel";

const PIN_KEY = "zerus.newSession.pinnedProviders";
const LIMIT = 3;

function readPins(): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(PIN_KEY) ?? "[]");
    if (Array.isArray(saved)) return [...new Set(saved.filter((v): v is string => typeof v === "string" && !!v))].slice(0, LIMIT);
  } catch { /* Optional local preference. */ }
  return [];
}

function contains(text: string, query: string) {
  const name = text.toLocaleLowerCase();
  return query.toLocaleLowerCase().trim().split(/\s+/).every(word => name.includes(word));
}

// The store alone groups profiles and decides which member each row launches.
// Filter those exact rows, including a shell only under All, without choosing one.
export function createLaunchFilter(s: Accessor<NewSessionState>) {
  const [query, setQuery] = createSignal("");
  const [agent, setAgent] = createSignal("");
  const [pins, setPins] = createSignal(readPins());
  const rows = createMemo(() => s().accounts);
  const groups = createMemo(() => {
    const counts = new Map<string, number>();
    for (const row of rows()) {
      if (!row.shell) counts.set(row.provider, (counts.get(row.provider) ?? 0) + 1);
    }
    return [...counts].sort((a, b) => b[1] - a[1]);
  }, [], { equals: (a, b) => a.length === b.length && a.every(([id, n], i) => id === b[i][0] && n === b[i][1]) });
  const counts = createMemo(() => new Map(groups()));
  const providers = createMemo(() => Array.from(counts().keys()));
  const active = createMemo(() => providers().length > 1 && providers().includes(agent()) ? agent() : "");
  const shortcuts = createMemo(() => [...new Set([...pins().filter(id => providers().includes(id)), ...providers()])].slice(0, LIMIT));
  const extra = () => active() && !shortcuts().includes(active()) ? active() : "";
  const matches = createMemo(() => rows().filter(row => !active() || row.provider === active()));
  const visible = createMemo(() => !query().trim() ? matches() : matches().filter(row =>
    contains([row.name, row.id, row.provider, providerName(row.provider)].join(" "), query())));
  const selected = () => rows()[s().account];
  const index = createMemo(() => visible().indexOf(selected()));
  const outside = () => index() < 0 && (!!active() || !!query().trim());
  function clear() { setAgent(""); setQuery(""); }
  createEffect(on(createMemo(() => s().host), clear, { defer: true }));
  createEffect(() => { if (agent() && !active()) setAgent(""); });
  function pin(id: string) {
    const list = pins().filter(key => providers().includes(key));
    const next = list.includes(id) ? list.filter(key => key !== id) : [...list, id].slice(0, LIMIT);
    setPins(next);
    try { localStorage.setItem(PIN_KEY, JSON.stringify(next)); } catch { /* Keep it for this dialog. */ }
  }
  return { query, setQuery, active, setAgent, counts, providers, shortcuts, extra, pins, pin, clear,
    matches, visible, selected, index, outside };
}

type Filter = ReturnType<typeof createLaunchFilter>;

function AgentMenu(props: { filter: Filter; pick(id: string): void }) {
  const f = props.filter;
  const [query, setQuery] = createSignal("");
  // Keep the open list under the pointer when the person pins a shortcut.
  const quick = new Set(f.shortcuts());
  const items = createMemo(() => f.providers().filter(id => contains(providerName(id) + " " + id, query()))
    .sort((a, b) => Number(quick.has(a)) - Number(quick.has(b))));
  const full = () => f.pins().filter(id => f.providers().includes(id)).length >= LIMIT;
  let menu!: HTMLDivElement;
  const keyDown = (e: KeyboardEvent) => {
    if (composing(e)) return;
    if (e.key === "Escape" && query()) { e.preventDefault(); e.stopPropagation(); setQuery(""); return; }
    if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
      e.preventDefault();
      if (items().length) props.pick(items()[0]);
      return;
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const buttons = [...menu.querySelectorAll<HTMLElement>(".ns-agent-choice")];
    const at = buttons.indexOf(document.activeElement as HTMLElement);
    const next = at < 0 && e.key === "ArrowUp" ? buttons.length - 1 : at + (e.key === "ArrowDown" ? 1 : -1);
    (buttons[next] ?? menu.querySelector("input"))?.focus();
  };
  return <div ref={menu} onKeyDown={keyDown}>
    <LaunchSearch id="ns-agent-search" label={tr("Find agent")} value={query()} onChange={setQuery} />
    <div class="ns-agent-list">
      <For each={items()} fallback={<span class="ns-empty">{tr("No matching agents")}</span>}>{(id, i) => {
        const pinned = () => f.pins().includes(id);
        const title = () => pinned() ? tr("Unpin %1", providerName(id)) : tr("Pin %1", providerName(id));
        return <div class="ns-agent-row" classList={{ separated: !query() && i() === items().length - LIMIT }}>
          <button type="button" class="ns-agent-choice" aria-pressed={id === f.active()} onClick={() => props.pick(id)}>
            <AccountGlyph provider={id} size={19} /><span class="ell">{providerName(id)}</span>
            <span class="tabular">{f.counts().get(id)}</span>
          </button>
          <button type="button" class="icon-btn ns-pin" title={title()} aria-label={title()} disabled={!pinned() && full()}
            aria-pressed={pinned()} onClick={() => f.pin(id)}><Icon name="pin" size={15} /></button>
        </div>;
      }}</For>
    </div>
    <div class="ns-pin-hint" role="status">{full() ? tr("Unpin an agent to add another.") : tr("Pin up to 3 agents for quick access")}</div>
  </div>;
}

export function LaunchAccounts(props: {
  state: Accessor<NewSessionState>; filter: Filter; enabled: boolean; open: boolean; toggle(v: boolean): void;
  choose(index: number): void; submit(): void; refresh(): void; children?: JSX.Element;
}) {
  const f = props.filter, s = props.state;
  let root!: HTMLElement, more!: HTMLButtonElement;
  const list = () => root.querySelector<HTMLElement>(".ns-accounts");
  const reveal = (focus = false) => queueMicrotask(() => {
    const ul = list(), row = ul?.querySelector<HTMLElement>(".on");
    if (!ul) return;
    if (focus) ul.focus({ preventScroll: true });
    if (!row) { ul.scrollTop = 0; return; }
    const area = ul.getBoundingClientRect(), box = row.getBoundingClientRect();
    if (box.top < area.top || box.bottom > area.bottom) ul.scrollTop += box.top - area.top - (area.height - box.height) / 2;
  });
  const identity = createMemo(() => f.selected()?.key);
  createEffect(on([identity, f.active, f.query], () => reveal()));
  createEffect(() => {
    if (props.open && (!props.enabled || f.providers().length <= LIMIT)) props.toggle(false);
  });
  const pick = (id: string) => {
    f.setAgent(id);
    props.toggle(false);
    root.querySelector<HTMLElement>(".ns-quick [aria-pressed=true]")?.focus({ preventScroll: true });
  };
  const choose = (index: number) => {
    const row = f.visible()[index];
    const at = s().accounts.indexOf(row);
    if (at >= 0 && props.enabled) props.choose(at);
  };
  const searchKey = (e: KeyboardEvent) => {
    if (composing(e) || (e.key !== "Enter" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    if (!f.visible().length) return;
    if (e.key === "Enter") choose(!f.query() && f.index() >= 0 ? f.index() : 0);
    list()?.focus({ preventScroll: true });
  };
  const label = () => f.selected() ? f.selected().name + " / " + providerName(f.selected().provider) : "";
  const moreLabel = () => f.extra() ? tr("More agents: %1", providerName(f.extra())) : tr("More agents and pinned filters");
  return <section ref={root} class="ns-launch-accounts" aria-label={tr("Account and agent")}>
    <div class="ns-filters">
      <Show when={f.providers().length > 1} fallback={<label for="ns-find">{tr("Account and agent")}</label>}>
        <div class="ns-quick" role="group" aria-label={tr("Filter by agent")}>
          <button type="button" aria-pressed={!f.active()} disabled={!props.enabled} onClick={() => pick("")}>{tr("All")}</button>
          <For each={f.shortcuts()}>{id =>
            <button type="button" aria-pressed={f.active() === id} disabled={!props.enabled}
              data-tip={providerName(id)} aria-label={providerName(id)} onClick={() => pick(id === f.active() ? "" : id)}>
              <AccountGlyph provider={id} size={18} /><span class="ell">{providerName(id)}</span>
            </button>
          }</For>
          <Show when={f.providers().length > LIMIT}>
            <button type="button" class="ns-more-agents" ref={more} disabled={!props.enabled} aria-haspopup="dialog"
              aria-expanded={props.open} aria-controls="ns-agents" aria-pressed={!!f.extra()} title={moreLabel()} aria-label={moreLabel()}
              onKeyDown={e => { if (e.key === "ArrowDown") { e.preventDefault(); props.toggle(true); } }}
              onClick={() => props.toggle(!props.open)}>
              <Show when={f.extra()} fallback={"+" + (f.providers().length - LIMIT)}>{id => <AccountGlyph provider={id()} size={18} />}</Show>
              <Icon name="chevron-down" size={13} />
            </button>
          </Show>
        </div>
      </Show>
      <LaunchSearch id="ns-find" label={f.extra() ? providerName(f.extra()) : tr("Find account")} disabled={!props.enabled}
        value={f.query()} count={f.query() ? f.visible().length + "/" + f.matches().length : String(f.visible().length)}
        onChange={f.setQuery} onKeyDown={searchKey} />
      <button type="button" class="icon-btn" disabled={!props.enabled || !s().refreshEnabled} aria-label={tr("Refresh accounts")}
        data-tip={tr("Refresh accounts")} onClick={props.refresh}><Icon name="refresh" size={15} /></button>
    </div>
    <Show when={props.open && f.providers().length > LIMIT}>
      <LaunchPanel id="ns-agents" anchor={more} label={tr("Filter by agent")} onClose={() => props.toggle(false)}>
        <AgentMenu filter={f} pick={pick} />
      </LaunchPanel>
    </Show>
    <div class="ns-grid">
      <AccountPicker id="ns-account" rows={f.visible()} selected={f.index()} enabled={props.enabled} grid onChoose={choose} onSubmit={props.submit} />
      <Show when={!f.visible().length && (f.query() || f.active())}>
        <span class="ns-empty" role="status">{tr("No matching accounts")}</span>
      </Show>
    </div>
    <div class="ns-selection">
      <Show when={f.selected()}>
        <button type="button" class="ns-current" data-tip={tr("Show selected account")} disabled={!props.enabled}
          onClick={() => { f.clear(); reveal(true); }}>
          <Icon name={f.outside() ? "undo-2" : "check"} size={14} /><span class="ell" title={label()}>{label()}</span>
        </button>
      </Show>
      <Show when={!f.outside()} fallback={<span class="ns-choose" role="status">{tr("Choose an account")}</span>}>
        <Show when={f.selected()?.profile?.permission_label.source ? f.selected()?.profile : undefined}>{p =>
          <span class="ns-perm dim" title={[trText(p().permission_hint), tr("Change it on the Accounts screen.")].join("\n")}>
            <Icon name="shield-check" size={14} />
            {p().permission_default ? tr("Permissions: %1 (Zerus default)", trText(p().permission_label)) : tr("Permissions: %1", trText(p().permission_label))}
          </span>
        }</Show>
      </Show>
    </div>
    {props.children}
  </section>;
}
