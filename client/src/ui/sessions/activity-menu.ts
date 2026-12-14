import { copyVerbatim } from "../../bridge";
import { tr } from "../../i18n";
import { setMenu, toast, type MenuEntry } from "../../store/ui";
import { activitySelectionText } from "./activity-virtual";

export function copyText(text: string, what = "") {
  void copyVerbatim(text).then(() => toast(tr("Copied"), what), () => toast(tr("Not copied"), tr("The clipboard is unavailable"), "error"));
}

type Link = {
  kind: "external" | "file" | "session";
  address?: string;
  open?: () => void;
};

/** Snapshot both the authored destination and the rendered label before
 * focusing the menu. A DOM href would resolve relative paths in the webview. */
export function linkMenu(event: MouseEvent & { currentTarget: HTMLElement }, link: Link) {
  event.preventDefault();
  event.stopPropagation();
  const node = event.currentTarget;
  const label = node.textContent ?? "";
  const items: MenuEntry[] = [];
  if (link.open) {
    items.push({
      label: link.kind === "external" ? tr("Open in browser") : link.kind === "file" ? tr("Open file reference") : tr("Open session"),
      icon: link.kind === "external" ? "external-link" : link.kind === "file" ? "file-text" : "arrow-right",
      hint: link.address, action: link.open,
    });
  }
  const address = link.address;
  if (address) {
    items.push({ label: link.kind === "session" ? tr("Copy session reference") : tr("Copy link address"),
      icon: "link", hint: address, action: () => copyText(address) });
  }
  if (label && label !== address) {
    items.push({ label: link.kind === "session" && !address ? tr("Copy session name") : tr("Copy link text"),
      icon: "copy", action: () => copyText(label) });
  }
  const selection = document.getSelection();
  if (selection && !selection.isCollapsed && selection.containsNode(node, true)) {
    const scroller = node.closest<HTMLDivElement>(".act-scroll");
    const text = scroller ? activitySelectionText(scroller) : selection.toString();
    if (text && text !== label && text !== address) {
      items.push({ separator: true }, { label: tr("Copy selection"), icon: "copy", action: () => copyText(text) });
    }
  }
  if (!items.length) return;
  const box = event.clientX || event.clientY ? undefined : node.getBoundingClientRect();
  setMenu({ x: box?.left ?? event.clientX, y: box?.bottom ?? event.clientY, items });
}
