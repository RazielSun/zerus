import { For, Show, createMemo, createSignal, createUniqueId } from "solid-js";
import { composer } from "../../store/composer";
import { selected, subagentOpen } from "../../store/ui";
import { tr } from "../../i18n";
import { Icon } from "../lib/icons";
import { heldMessage } from "./held-message";

/** One read-only preview for the original send while the service holds it.
 * A refresh of the same request keeps the disclosure and its reading position. */
export function HeldMessage() {
  const held = createMemo(() => heldMessage(composer.held(), composer.view(), selected(), !!subagentOpen()));
  return <Show keyed when={held()?.request_id}>{_request => {
    const [expanded, setExpanded] = createSignal(false);
    const details = createUniqueId();
    const message = () => held()!;
    const label = () => message().after_resume ? tr("Sends when the session resumes") : tr("Sends after compaction");
    const files = () => message().attachments;
    return (
      <section class="act-held cmp-col" aria-label={label()}>
        <button type="button" class="act-held-toggle" aria-expanded={expanded()} aria-controls={details}
          onClick={() => setExpanded(open => !open)}>
          <Icon name="clock" size={15} />
          <span class="act-held-label" role="status">{label()}</span>
          <Show when={files().length}>
            <span class="act-held-count" aria-label={tr("%1 attached", files().length)}>
              <Icon name="paperclip" size={12} />{files().length}
            </span>
          </Show>
          <Icon class="act-held-chevron" name="chevron-down" size={14} />
          <Show when={!expanded()}>
            <span class="act-held-preview">{message().text.trim() || files()[0]}</span>
          </Show>
        </button>
        <div class="act-held-details" id={details} hidden={!expanded()} tabindex="0">
          <Show when={expanded()}>
            <Show when={message().text}><p class="wrap-pre">{message().text}</p></Show>
            <Show when={files().length}>
              <ul class="act-held-files" aria-label={tr("Attachments")}>
                <For each={files()}>{name => <li><Icon name="paperclip" size={12} />{name}</li>}</For>
              </ul>
            </Show>
            <p class="act-held-note">{tr("Zerus will send this message once, automatically. You can no longer cancel it. If it isn't sent, it returns to the composer.")}</p>
          </Show>
        </div>
      </section>
    );
  }}</Show>;
}
