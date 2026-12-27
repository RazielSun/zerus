import { expect, it, vi } from "vitest";
import { watchReviewLinks } from "./reviewLinks";

const first = "install-kiln.batch-watch@" + "a8".repeat(32);
const second = "install-kiln.shift-handoff@" + "ba".repeat(32);
const tick = () => new Promise(resolve => setTimeout(resolve, 0));

it("consumes exactly one cold review after subscribing and rechecks wakeups", async () => {
  const values = [first, null, second, "install-../file@" + "b".repeat(64)];
  let wake!: () => void;
  const off = vi.fn(), open = vi.fn(async (_: string) => {});
  const stop = watchReviewLinks({
    subscribe: async handler => { wake = handler; return off; },
    take: async () => values.shift() ?? null, open,
  });
  await tick();
  expect(open.mock.calls).toEqual([[first]]);
  wake(); wake();
  await tick();
  expect(open.mock.calls).toEqual([[first], [second]]);
  wake(); await tick();
  stop(); wake(); await tick();
  expect(open).toHaveBeenCalledTimes(2);
  expect(off).toHaveBeenCalledOnce();
});

it("does not lose an initial link when a duplicate wake is still on its way", async () => {
  let wake!: () => void;
  const open = vi.fn(async (_: string) => {});
  let once = false;
  const stop = watchReviewLinks({
    subscribe: async handler => { wake = handler; return () => {}; },
    take: async () => {
      if (once) return null;
      once = true;
      wake();
      return first;
    },
    open,
  });
  await tick();
  expect(open.mock.calls).toEqual([[first]]);
  stop();
});

it("drops a late reply on teardown", async () => {
  let resolve!: (value: string) => void;
  const pending = new Promise<string>(done => { resolve = done; });
  const open = vi.fn();
  const stop = watchReviewLinks({ subscribe: async () => () => {}, take: () => pending, open });
  await tick();
  stop(); resolve(first); await tick();
  expect(open).not.toHaveBeenCalled();
});

it("uses a separate anchor for exact metric reviews and rejects extra actions", async () => {
  const anchor = "wasm-ember.phase-progress@" + "5".repeat(64);
  const values = [anchor, anchor + "&run=1"];
  let wake!: () => void;
  const open = vi.fn(async (_: string) => {});
  const stop = watchReviewLinks({
    subscribe: async handler => { wake = handler; return () => {}; },
    take: async () => values.shift() ?? null, open,
  });
  await tick();
  wake();
  await tick();
  expect(open.mock.calls).toEqual([[anchor]]);
  stop();
});
