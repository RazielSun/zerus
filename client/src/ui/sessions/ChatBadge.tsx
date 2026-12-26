import { createContext, Show, useContext } from "solid-js";
import type { createChatBadges } from "../../store/externalChat";
import type { Session } from "./types";

export const ChatBadges = createContext<ReturnType<typeof createChatBadges>>();

export function ChatBadge(props: { session: Session }) {
  const lookup = useContext(ChatBadges);
  return <Show when={lookup?.(props.session)}>{match => {
    const label = () => `${match().provider.settings.label} — ${match().binding.chat}`;
    return <span class="sc-chat" role="img" title={label()} aria-label={label()}>
      {match().provider.badge()}
    </span>;
  }}</Show>;
}
