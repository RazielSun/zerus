// @vitest-environment happy-dom
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { expect, it, vi } from "vitest";
import { SearchNavigation } from "./SearchNavigation";

const fixture = vi.hoisted(() => ({ activate: vi.fn(), cursor: vi.fn() }));
vi.mock("../../store/searchSelection", () => ({
  searchPreview: () => ({ key: "two", hit: { message_id: "same" } }),
}));
vi.mock("../../store/contentSearch", () => ({
  activateSearchItem: fixture.activate,
  setSearchCursor: fixture.cursor,
  searchItems: () => [
    { id: "group:one", session: { key: "one" } },
    { id: "one-match", session: { key: "one" }, found: { hit: { message_id: "same" } } },
    { id: "two-match", session: { key: "two" }, found: { hit: { message_id: "same" } } },
  ],
}));

it("counts only messages and chooses the exact session when two IDs coincide", () => {
  const host = document.createElement("div");
  document.body.append(host);
  const dispose = render(() => createComponent(SearchNavigation, { canShow: false, context: false, toggle() {} }), host);
  try {
    expect(host.textContent).toContain("Match 2 of 2");
    expect(host.querySelectorAll("button")).toHaveLength(2);
    expect(host.querySelector<HTMLButtonElement>('[aria-label="Next match"]')!.disabled).toBe(true);
    host.querySelector<HTMLButtonElement>('[aria-label="Previous match"]')!.click();
    expect(fixture.cursor).toHaveBeenCalledWith("one-match");
    expect(fixture.activate).toHaveBeenCalledWith(expect.objectContaining({ id: "one-match" }));
  } finally { dispose(); host.remove(); }
});
