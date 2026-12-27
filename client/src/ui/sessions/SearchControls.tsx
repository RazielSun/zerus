import { For, Show } from "solid-js";
import { pinSearch, searchFilter, searchPin, setSearchFilter, type SearchFilter } from "../../store/searchScope";
import { setMenu } from "../../store/ui";
import { tr } from "../../i18n";
import { Icon } from "../lib/icons";

const main: SearchFilter[] = ["chat", "mine", "reply"];
const more: SearchFilter[] = ["all", "tool", "output", "peer", "log", "unknown"];
export const filterLabel = (filter: SearchFilter) => ({
  chat: tr("Conversation"), mine: tr("Mine"), reply: tr("Replies"), all: tr("All activity"),
  tool: tr("Tool calls"), output: tr("Tool output"), peer: tr("Between agents"),
  log: tr("Logs and events"), unknown: tr("Unknown origin"),
})[filter];

export function SearchControls() {
  const menu = (button: HTMLElement) => {
    const rect = button.getBoundingClientRect();
    setMenu({ x: rect.left, y: rect.bottom, items: more.map((id) => ({
      label: filterLabel(id), checked: searchFilter() === id, action: () => setSearchFilter(id),
    })) });
  };
  return <>
    <Show when={searchPin()}>{(pin) =>
      <div class="search-pin">
        <Icon name="square-terminal" size={14} />
        <strong class="ell" title={pin().target.name}>{pin().title || pin().target.name}</strong>
        <span class="ell">{pin().machine}</span>
        <button type="button" onClick={() => pinSearch()}>{tr("All sessions")} <Icon name="x" size={12}/></button>
      </div>
    }</Show>
    <div class="search-filters" role="group" aria-label={tr("Search in")}>
      <For each={main}>{(id) => <button type="button" aria-pressed={searchFilter() === id}
        title={id === "chat" ? tr("Your messages and agent replies") : filterLabel(id)}
        onClick={() => setSearchFilter(id)}>{filterLabel(id)}</button>}</For>
      <button type="button" aria-haspopup="menu" aria-pressed={more.includes(searchFilter())}
        title={more.includes(searchFilter()) ? filterLabel(searchFilter()) : tr("More")}
        onClick={(event) => menu(event.currentTarget)}>
        <span class="ell">{more.includes(searchFilter()) ? filterLabel(searchFilter()) : tr("More")}</span>
        <Icon name="chevron-down" size={12} />
      </button>
    </div>
  </>;
}
