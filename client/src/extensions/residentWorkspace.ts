import { createEffect, lazy, on, onCleanup } from "solid-js";
import { tr, trNoop } from "../i18n";
import { page, setPage, subagentOpen } from "../store/ui";
import type { Session } from "../ui/sessions/types";
import { residents } from "./resident";

export function sessionResidents(row: Session | undefined) {
  if (!residents.available() || !row || row.computer !== "" || row.discovered || row.archiveId ||
      row.state === "archived" || subagentOpen()) return [];
  return residents.entries().filter(({ target }) => row.name === target.name && row.sessionId === target.sessionId &&
    row.runId === target.runId && row.conversationId === target.conversationId);
}

const route = "services";
export const residentWorkspace = {
  id: "service.view/1",
  pages: [{
    id: route, visible: residents.available,
    screen: lazy(() => import("../ui/screens/ResidentServices").then(m => ({ default: m.ResidentScreen }))),
  }],
  rail: [{
    id: route, icon: "cpu", label: trNoop("Services"), tip: trNoop("Local services"),
    visible: () => residents.available() && residents.entries().length > 0,
  }],
  tabs: [{
    id: "resident",
    entry: (row: Session | undefined) => ({
      id: "resident" as const, label: tr("Services"), show: sessionResidents(row).length > 0,
    }),
    screen: lazy(() => import("../ui/screens/ResidentServices").then(m => ({ default: m.ResidentTab }))),
  }],
  mount() {
    // No background polling. An install after startup is discoverable via
    // Extensions or on returning to the desktop window.
    createEffect(on(residents.available, active => {
      if (!active) return;
      let last = Number.NEGATIVE_INFINITY;
      const discover = () => {
        const now = performance.now();
        if (document.hidden || now - last < 5000) return;
        last = now;
        void residents.refresh();
      };
      discover();
      window.addEventListener("focus", discover);
      document.addEventListener("visibilitychange", discover);
      onCleanup(() => {
        document.removeEventListener("visibilitychange", discover);
        window.removeEventListener("focus", discover);
        residents.reset();
      });
    }));
    createEffect(() => {
      if (page() === route && !residents.available()) setPage("sessions");
    });
  },
} as const;
