// @vitest-environment happy-dom
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { expect, it, vi } from "vitest";
import { project, type Query, type Result } from "./report";
import TokenUsage from "./TokenUsage";

vi.mock("./data", () => ({
  loader: (callback: (result: Result, q: Query) => void) => ({
    load: async () => ({ enabled: true, days: 14, now: Date.now(), trimmed: 0 }),
    query: (q: Query) =>
      callback(
        project(
          [[q.time[0], "codex", "s", "a", "gpt-6.3-astra", 100, 200, 800, null, 20, null]],
          { session: new Map(), project: new Map(), account: new Map(), machine: "Example" },
          q,
        ),
        q,
      ),
    stop: () => {},
  }),
}));
it("keeps the opener or active tab focused, shows counts, and stages only explicit filter picks", async () => {
  const root = document.createElement("div");
  document.body.append(root);
  const stop = render(() => createComponent(TokenUsage, { close: () => {} }), root);
  const button = (selector: string) => document.querySelector<HTMLButtonElement>(selector)!;
  const click = (selector: string) => {
    const el = button(selector);
    el.focus();
    el.click();
    return el;
  };
  const escape = () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  try {
    await vi.waitFor(() => expect(root.querySelectorAll(".tu-bar").length).toBe(24));
    const date = click(".tu-date");
    expect(document.querySelector('input[type="date"]')).toBeTruthy();
    expect(document.activeElement).toBe(date);
    escape();
    expect(document.activeElement).toBe(date);
    const trigger = click(".tu-accounts");
    expect(document.activeElement).toBe(trigger);
    const models = click(".tu-picker nav button:nth-child(6)");
    await vi.waitFor(() => expect(document.querySelector(".tu-choices")?.textContent).toContain("gpt-6.3-astra"));
    expect(document.activeElement).toBe(models);
    expect(document.querySelector(".tu-options .tu-count")?.textContent).toBe("0");
    click(".tu-choices input");
    expect(document.querySelector(".tu-options .tu-count")?.textContent).toBe("1");
    expect(root.querySelector(".tu-strip")?.textContent).toBe("");
    click(".tu-picker .primary");
    expect(root.querySelector(".tu-strip")?.textContent).toContain("gpt-6.3-astra");
    expect(document.activeElement).toBe(trigger);
  } finally {
    stop();
    root.remove();
  }
});
