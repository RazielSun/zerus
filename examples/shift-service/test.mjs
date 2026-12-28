// Standalone tests for the module built from shift.c. No host libraries required.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const module = new WebAssembly.Module(readFileSync(process.argv[2]));
assert.deepEqual(WebAssembly.Module.imports(module), []);
assert.deepEqual(WebAssembly.Module.exports(module).map(({ name }) => name).sort(),
  ["memory", "zerus_step_v1"]);

const [init, observe, wake, receipt, act] = [0, 1, 2, 3, 4];
function step({ state }, event, value = 0, cursor = 17, capacity = 8192) {
  // Start cold on every event. The only continuity comes from the state bytes.
  const { memory, zerus_step_v1 } = new WebAssembly.Instance(module).exports;
  const bytes = Buffer.from(memory.buffer);
  assert.equal(bytes.length, 131072);
  const input = 98304;
  const output = 114688;
  [state.length, event, value, cursor].forEach((n, i) => bytes.writeUInt32LE(n, input + 4 * i));
  bytes.write(state, input + 16, "ascii");
  const count = zerus_step_v1(input, 16 + state.length, output, capacity);
  if (!count) return null;
  assert.ok(count > 0 && count <= capacity);
  return JSON.parse(bytes.toString("utf8", output, output + count));
}

const start = step({ state: "" }, init);
assert.deepEqual(start.page.rows.slice(0, 2), [
  { label: "Prepare brief", value: "Queued" },
  { label: "Send brief", value: "Blocked" },
]);
assert.equal(start.wakeMs, null);
assert.equal(step(start, receipt, 1), null);
assert.equal(step(start, act, 3), null);
assert.equal(step(start, init), null);
assert.equal(step({ state: "ff" + start.state.slice(2) }, wake), null);
assert.equal(step(start, observe, 1, 17, 8), null);

const idle = step(start, observe, 1);
assert.equal(idle.wakeMs, 50);
const paused = step(idle, act, idle.page.actions[0].id);
for (const held of [paused, step(idle, observe, 2), step(idle, observe, 3)]) {
  assert.equal(held.wakeMs, null);
  assert.deepEqual(step(held, wake), held);
}
assert.deepEqual(step(paused, act, paused.tab.actions[0].id), idle);

const pending = step(idle, wake);
assert.deepEqual(pending.intent, { text: "Please review the shift brief." });
assert.equal(pending.page.rows[0].value, "Done");
assert.equal(pending.wakeMs, null);
assert.equal(step(pending, receipt, 0), null);
assert.equal(step(pending, wake).intent, null);
for (const [result, description] of [[1, "Accepted"], [3, "Unknown"]]) {
  const end = step(pending, receipt, result);
  assert.equal(end.page.rows[1].value, description);
  assert.deepEqual(end.page.actions, []);
  assert.equal(step(end, receipt, 1), null);
  assert.equal(step(end, act, 3), null);
  assert.deepEqual(step(step(end, observe, 1), wake), end);
}

const refused = step(pending, receipt, 2);
assert.deepEqual(step(refused, wake), refused);
const retry = step(refused, act, refused.page.actions[0].id);
assert.equal(retry.page.rows[0].value, "Done");
assert.equal(retry.page.rows[1].value, "Queued");
const second = step(retry, wake, 0, 18);
assert.deepEqual(second.intent, pending.intent);
assert.equal(second.page.rows[3].value, "Refused");
const final = step(second, receipt, 2);
assert.deepEqual(final.page.actions, []);
assert.equal(step(final, act, 3), null);
assert.deepEqual(step(final, wake), final);
console.log("Shift Desk guest checks passed.");
