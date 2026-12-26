import { createContext, Show, useContext } from "solid-js";
import { scopeLabel, type createChatBadges } from "../../store/externalChat";
import type { Session } from "./types";

export const ChatBadges = createContext<ReturnType<typeof createChatBadges>>();

export function ChatBadge(props: { session: Session }) {
  const lookup = useContext(ChatBadges);
  return <Show when={lookup?.(props.session)}>{match => {
    const label = () => {
      const { provider, binding } = match();
      const scope = binding.scope ? ' (' + scopeLabel(binding.scope) + ')' : "";
      return provider.settings.label + " — " + binding.chat + scope;
    };
    return <span class="sc-chat" data-scope={match().binding.scope} role="img" title={label()} aria-label={label()}>
      {match().provider.badge()}
    </span>;
  }}</Show>;
}
