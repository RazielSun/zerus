import { tr } from "../../i18n";
import type { Session } from "./types";

export const speeds = ["standard", "fast", "ultrafast"] as const;
export type Speed = NonNullable<Session["speed"]>;

export function reportedSpeed(value: unknown): Speed | undefined {
  return value === "standard" || value === "fast" || value === "ultrafast" ? value : undefined;
}

export function speedLabel(speed: string) {
  return speed === "fast" ? tr("Fast") : speed === "ultrafast" ? tr("Ultrafast") : tr("Standard");
}

export function acceleratedSpeed(speed?: string) {
  return speed === "fast" || speed === "ultrafast" ? speed : undefined;
}

export function speedMatches(speed: Speed | undefined, query: string) {
  if (!speed) return false;
  const needle = query.trim().toLowerCase();
  return speed === needle || speedLabel(speed).toLowerCase() === needle
    || (speed === "ultrafast" && needle === "ultra fast");
}
