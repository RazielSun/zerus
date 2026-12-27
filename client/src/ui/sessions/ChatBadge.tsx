import { createContext, Show, useContext } from "solid-js";
import { automaticFor, scopeLabel, type createChatBadges } from "../../store/externalChat";
import { tr } from "../../i18n";
import type { Session } from "./types";

export const ChatBadges = createContext<ReturnType<typeof createChatBadges>>();

export function ProjectChatBadge(props: { project: string }) {
  const lookup = useContext(ChatBadges);
  return <Show when={lookup?.project(props.project)}>{match => {
    const shared = () => match().forum.project === null;
    const label = () => {
      const { provider, forum } = match();
      const scope = shared() ? tr("Shared group") : tr("Project group");
      const mode = automaticFor(forum, props.project) ? tr("New sessions connect automatically") : tr("Connect sessions manually");
      return `${provider.settings.label} — ${scope} — ${forum.title}\n${mode}`;
    };
    return <span class="project-chat" data-scope={shared() ? "global" : "project"} role="img" title={label()} aria-label={label()}>
      {match().provider.badge()}
    </span>;
  }}</Show>;
}

export function ChatBadge(props: { session: Session }) {
  const lookup = useContext(ChatBadges);
  return <Show when={lookup?.session(props.session)}>{match => {
    const label = () => {
      const { provider, binding } = match();
      const scope = binding.private_topic ? ' (' + tr("Only you") + ')' : binding.scope ? ' (' + scopeLabel(binding.scope) + ')' : "";
      return provider.settings.label + " — " + binding.chat + scope;
    };
    return <span class="sc-chat" data-scope={match().binding.scope} role="img" title={label()} aria-label={label()}>
      {match().provider.badge()}
    </span>;
  }}</Show>;
}
