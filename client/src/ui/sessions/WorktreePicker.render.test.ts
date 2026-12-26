// @vitest-environment happy-dom
import { expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { ChooseWorktreeDialog } from "./WorktreePicker";

it("only accepts a visible, available path from a filtered catalog", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  const onUse = vi.fn(), onClose = vi.fn();
  const worktrees = Array.from({ length: 240 }, (_, i) => ({
    path: "/fixture/tree-" + i, branch: "feature/branch-" + i, kind: "linked", available: i !== 42,
  }));
  const dispose = render(() => createComponent(ChooseWorktreeDialog, {
    machine: "fixture", path: worktrees[0].path, sessions: () => [], online: () => true, style: () => "posix",
    reads: { snapshot: async () => ({}), catalog: async () => ({ state: "ok", worktrees }) }, onUse, onClose,
  }), host);
  try {
    await Promise.resolve();
    const search = host.querySelector<HTMLInputElement>("#wt-search")!;
    const use = host.querySelector<HTMLButtonElement>(".wt-dlg .primary")!;
    const filter = (value: string) => {
      search.value = value;
      search.dispatchEvent(new Event("input", { bubbles: true }));
    };
    const enter = () => search.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(host.querySelectorAll(".wt-tree [role=option]")).toHaveLength(240);
    filter("missing");
    enter();
    expect(use.disabled).toBe(true);
    filter("tree-42");
    enter();
    expect(use.disabled).toBe(true);
    filter("FEATURE/branch-239 tree-23");
    expect(host.querySelectorAll(".wt-tree [role=option]")).toHaveLength(1);
    expect(use.disabled).toBe(true);
    enter();
    expect(use.disabled).toBe(false);
    filter("tree-16");
    use.click();
    expect(onUse).not.toHaveBeenCalled();
    filter("");
    use.click();
    expect(onUse).toHaveBeenCalledExactlyOnceWith("/fixture/tree-239");
    expect(onClose).toHaveBeenCalledOnce();
  } finally { dispose(); host.remove(); }
});
