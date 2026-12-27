import { lazy } from "solid-js";
import { tr, trNoop } from "../../i18n";
import { LazyBoundary } from "../../ui/lazy-boundary";
import { SectionHead, Status } from "../../ui/screens/settings/ui";
import { extensionEnabled, extensions, type ExtensionFor } from "../registry";

const id = "messaging.telegram" satisfies ExtensionFor<"messaging.adapter">;
const TelegramForm = lazy(() => import("../../ui/screens/settings/Telegram").then(m => ({ default: m.TelegramForm })));

export function TelegramLoading() {
  return <Status kind="busy">{tr("Loading settings…")}</Status>;
}

// Listing integrations must not load a credential form or query a bot.
export const telegram = {
  id,
  privateTopics: true,
  badge: () => <svg viewBox="0 0 24 24" aria-hidden="true">
    <circle cx="12" cy="12" r="12" fill="var(--chat-color, #229fdf)" />
    <path fill="white" d="M4.6 11.6 18.7 6c1-.4 1.52-.07 1.28 1.15L17.6 18c-.18.98-.85 1.08-1.6.61l-4.9-3.68-2.37 2.25.43-3.76 7.63-5.22c.19-.14.12-.34-.23-.18l-9.08 4.86-2.95-.85c-.37-.11-.36-.29.07-.43Z" />
  </svg>,
  settings: {
    id: "telegram", group: trNoop("Integrations"), label: extensions[id].label, icon: "send",
    visible: () => extensionEnabled(id),
    // Search needs its anchor immediately, even on the first lazy import.
    component: () => <>
      <SectionHead title={extensions[id].label} />
      <div data-setting="telegram"><LazyBoundary loading={<TelegramLoading />}><TelegramForm /></LazyBoundary></div>
    </>,
    topics: [{ label: trNoop("Bot token"), anchor: "telegram", aliases: trNoop("External Chat") },
      { label: trNoop("Collect forwards"), anchor: "telegram", aliases: trNoop("Send collected messages") },
      { label: trNoop("Voice notes"), anchor: "telegram", aliases: trNoop("Voice provider") },
      { label: trNoop("Bot profile"), anchor: "telegram", aliases: trNoop("Sync profile") },
      { label: trNoop("Progress updates"), anchor: "telegram", aliases: trNoop("Send progress updates") },
      { label: trNoop("Card icons"), anchor: "telegram", aliases: trNoop("Group colors") },
      { label: trNoop("Topic groups"), anchor: "telegram", aliases: trNoop("Automatic export") }],
  },
  connectHint: trNoop("Connect Telegram in Settings first."),
  groupHint: trNoop("Choose a private Telegram group without topics."),
  selectGroup: trNoop("Select Telegram Group"),
  errors: [
    trNoop("Reset another project rule before adding one."),
    trNoop("Collection not sent. Send fewer messages and keep attachments under 20 MiB in total."),
    trNoop("Could not confirm the Telegram collection card. Use /send or /cancel in the chat."),
    trNoop("Remove a trusted account or access list before adding another."),
    trNoop("This account already has access."),
    trNoop("Account selection expired. Choose the account again."),
    trNoop("Both the bot and this account must be Telegram group administrators."),
    trNoop("Voice notes are off. Choose a provider in Telegram settings in Zerus."),
    trNoop("The voice provider or session changed. Check Telegram settings in Zerus and resend the voice note."),
    trNoop("Could not transcribe the voice note. Check the voice provider in Zerus or send text."),
    trNoop("Send a Telegram voice note in Ogg Opus format, up to 2 minutes long."),
    trNoop("No speech was recognized. Record another voice note or send text."),
    trNoop("Zerus could not send this transcript as a message. Please send text."),
    trNoop("Choose a private Telegram group without topics."),
    trNoop("Choose a private Telegram group with topics enabled."),
    trNoop("Give the bot Manage Topics permission in Telegram."),
    trNoop("Enable topics in private chats for this bot in BotFather first."),
    trNoop("Finish the current turn and check pending deliveries before moving this chat."),
    trNoop("Could not confirm the topic rename. Check the title in Telegram."),
    trNoop("Topic creation is uncertain. Check Telegram before trying again."),
    trNoop("Remove a topic group before adding another."),
    trNoop("Remove an automatic export exception before adding another."),
    trNoop("Automatic export is busy. Add the session to export manually."),
    trNoop("Session setup timed out. Add the session to export manually."),
    trNoop("Allow the bot to join groups and read group messages in BotFather."),
    trNoop("Another service is already using this bot."),
    trNoop("Chat disconnected. Remove the bot from the group in Telegram."),
    trNoop("Telegram still has pending updates. Try connecting again shortly."),
    trNoop("Complete pairing in Telegram first."),
    trNoop("Connect Telegram in Settings first."),
    trNoop("Could not open Telegram."),
    trNoop("Enter a valid Telegram bot token."),
    trNoop("Telegram is unavailable. Check your connection."),
    trNoop("Send a nonempty file up to 10 MiB."),
    trNoop("Zerus could not download the attachment. Please resend it."),
    trNoop("Telegram rate limit reached. Try again later."),
    trNoop("Telegram refused the request. Check the bot token and permissions."),
    trNoop("This bot has a webhook. Use a dedicated bot for Zerus."),
  ],
} as const;
