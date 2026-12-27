import { Show, createMemo } from "solid-js";
import { tr } from "../../i18n";
import { searchItems, activateSearchItem, setSearchCursor } from "../../store/contentSearch";
import { searchPreview } from "../../store/searchSelection";
import { Icon } from "../lib/icons";

export function SearchNavigation(props: { context: boolean; canShow: boolean; toggle(): void }) {
  const matches = createMemo(() => searchItems().filter((item) => item.found));
  const position = createMemo(() => {
    const p = searchPreview();
    return matches().findIndex((item) => item.session.key === p?.key && item.found?.hit.message_id === p.hit.message_id);
  });
  const move = (offset: number) => {
    const item = matches()[position() + offset];
    if (item) { setSearchCursor(item.id); activateSearchItem(item); }
  };
  return <div class="row search-navigation">
    <Icon name="search" size={14} />
    <Show when={position() >= 0} fallback={tr("Search result")}>
      <span>{tr("Match %1 of %2", position() + 1, matches().length)}</span>
      <button class="icon-btn small" aria-label={tr("Previous match")} disabled={position() <= 0}
        onClick={() => move(-1)}><Icon name="arrow-up" size={14} /></button>
      <button class="icon-btn small" aria-label={tr("Next match")} disabled={position() + 1 >= matches().length}
        onClick={() => move(1)}><Icon name="arrow-down" size={14} /></button>
    </Show>
    <span class="grow" />
    <Show when={props.canShow}>
      <button class="btn small ghost" onClick={props.toggle}>{props.context ? tr("Hide context") : tr("Show context")}</button>
    </Show>
  </div>;
}
