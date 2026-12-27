import { describe, expect, it } from "vitest";
import { buildTranscript, createTranscriptProjection, timeText } from "./transcript";
import type { ActivityEvent, LocalMessage } from "../../types";
import type { OutboxItem } from "./types";

const request = "00000001-2222-4444-8888-000000000001";
const native = "00000002-2222-4444-8888-000000000002";
const client = "00000003-2222-4444-8888-000000000003";
const second = "00000004-2222-4444-8888-000000000004";
const scope = { run_id: "r", conversation_id: "c" };
const file = { request_id: request, index: 0, name: "notes.md", mime: "text/plain", bytes: 4, reference: "[File #1]" };
const text = "What did the tests show?";
const receipt = { ...scope, request_id: request, native_queued_message_id: native, type: "CodexQueueReceipt", status: "submitted",
  transport: "codex_queue", source: "hgs_delivery", message_id: request, at: 5, detail: text, attachments: [file] };
const summary = (rows: readonly ActivityEvent[]) => ({ ...scope, codex_queued_messages: rows });
const id = `local-${request}`;
const local: LocalMessage = { ...scope, id: request, message_id: native, source: "zerus_codex_queue", text, submitted_at: 5,
  status: "sent", attachments: [file], uncertain: false, error: "", submitted_text: null, voice: null };
const waiting: OutboxItem = { ...scope, handle: 1, request_id: request, preview: text, attachments: [file], state: "reserved" };

describe("ordinary Send through a Codex task queue", () => {
  const turn = "00000006-2222-4444-8888-000000000006";
  const item = "00000007-2222-4444-8888-000000000007";
  const image = { ...file, name: "pasted-image.png", mime: "image/png", reference: "[Image #1]" };
  const authored = "[Image #1] Check the wording";
  const raw = '[Image #1] (Inspect the attached image at "/fixture/attachments/message-testing/01-pasted-image.png") Check the wording';
  const send = { ...local, source: "zerus_outbox", message_id: request, codex_task_queue_id: native,
    text: authored, submitted_text: raw, attachments: [image] };
  const state = { ...scope, request_id: request, native_queued_message_id: native, codex_client_id: client, native_queue_state: "consumed" };
  const hook = { type: "UserPromptSubmit", seq: 10, at: 8, run_id: scope.run_id, codex_activity_turn: turn,
    detail: raw, message_text: raw, message_text_truncated: false };
  const body = { type: "UserMessageBody", source: "codex_transcript", conversation_id: scope.conversation_id,
    message_id: item, codex_client_id: client, codex_activity_turn: turn, at: 8.03, detail: raw, message_text_truncated: false };
  const files = { type: "UserPromptSubmit", source: "hgs_delivery", message_id: request, at: 5,
    detail: authored, submitted_text: raw, attachments: [image] };
  // Codex can publish a second transcript body without the queue client or turn.
  const plain = { ...body, message_id: "msg_" + item, codex_client_id: undefined, codex_activity_turn: undefined };
  const snapshot = { ...scope, codex_task_queue_states: [state], user_message_bodies: [plain, body], attachment_messages: [files] };
  const original = { id, kind: "user", body: authored, attachments: [{ request_id: request, index: 0, name: image.name }] };

  it("uses one external photo receipt before and after the matching prompt and after a reload", () => {
    const projection = createTranscriptProjection();
    const provider = "messaging.telegram";
    const photo = { ...receipt, ...state, detail: authored, attachments: [image], messaging_provider: provider };
    const attachment_messages = [{ ...files, transport: "codex_queue", messaging_provider: provider }];
    const delivered = { ...summary([photo]), user_message_bodies: [plain, body], attachment_messages };
    expect(projection.build([], { ...summary([{ ...photo, native_queue_state: "queued" }]), attachment_messages }, []))
      .toMatchObject([{ ...original, kind: "receipt", messagingProvider: provider }]);
    const expected = [{ ...original, messagingProvider: provider }];
    expect(projection.build([hook], delivered, [])).toMatchObject(expected);
    projection.reset();
    expect(projection.build([hook], delivered, [])).toMatchObject(expected);
  });

  it.each(["zerus_outbox", "zerus_terminal_status"])("keeps the original image instead of the expanded path for %s", source => {
    const p = createTranscriptProjection();
    const row = { ...send, source };
    expect(p.build([], scope, [row])).toMatchObject([original]);
    expect(p.build([hook], { ...snapshot, attachment_messages: [] }, [row])).toMatchObject([
      { ...original, local: { codexQueueState: "consumed" } },
    ]);
    expect(p.build([hook], snapshot, [row])).toMatchObject([original]);
    expect(p.build([hook], snapshot, [])).toMatchObject([original]);
    p.reset();
    expect(p.build([hook], snapshot, [])).toMatchObject([{ body: authored, attachments: original.attachments }]);
    expect(buildTranscript([hook], snapshot, [row])).toMatchObject([original]);
  });

  it("keeps the submitted file path collapsed while the native body is still arriving", () => {
    const p = createTranscriptProjection();
    const build = (state: Record<string, unknown>, events = [hook], row = send) =>
      p.build(events, { ...scope, ...state }, [row], [], [], { terminalScope: scope });
    expect(build({})).toMatchObject([original, { id: "s10", compactNativeInput: "codex" }]);
    expect(build(snapshot)).toMatchObject([original]);
    const manual = { ...hook, seq: 11, codex_activity_turn: second };
    const two = build(snapshot, [hook, manual]);
    expect(two.map(row => row.id)).toEqual([id, "s11"]);
    expect(two[1]).not.toHaveProperty("compactNativeInput");
    for (const events of [[hook, manual], [{ ...hook, message_text_truncated: true }], [{ ...hook, message_text: "unrelated" }]]) {
      expect(build({}, events).some(row => "compactNativeInput" in row)).toBe(false);
    }
    expect(build({}, [hook], { ...send, attachments: [{ ...image, request_id: second }] })[1]).not.toHaveProperty("compactNativeInput");
  });

  it("uses the consumed turn across intervening replies and preserves an independent identical prompt", () => {
    const manual = { ...hook, seq: 6, codex_activity_turn: second };
    const before = { type: "AgentMessage", seq: 7, at: 30, detail: "Before" };
    const rows = createTranscriptProjection().build([manual, before, { ...hook, at: 80 }],
      { ...snapshot, user_message_bodies: [{ ...body, at: 80.03 }] }, [send]);
    expect(rows.map(row => row.id)).toEqual([id, "s6", "s7"]);
  });

  it("keeps both originals when two ordinary sends have the same text", () => {
    const another = "00000008-2222-4444-8888-000000000008";
    const next = { ...state, request_id: second, native_queued_message_id: another,
      codex_client_id: "00000009-2222-4444-8888-000000000009" };
    const first = { ...send, text, submitted_text: text, attachments: [] };
    const repeat = { ...first, id: second, message_id: second, codex_task_queue_id: another, submitted_at: 6 };
    const prompt = { ...hook, detail: text, message_text: text };
    const inputs = [prompt, { ...prompt, seq: 11, codex_activity_turn: second }];
    const bodies = [{ ...body, detail: text }, { ...body, detail: text, message_id: another,
      codex_activity_turn: second, codex_client_id: next.codex_client_id }];
    const rows = createTranscriptProjection().build(inputs,
      { ...scope, codex_task_queue_states: [state, next], user_message_bodies: bodies }, [first, repeat]);
    expect(rows.map(row => row.id)).toEqual([id, `local-${second}`]);
  });

  it("retains the independent hook when identity, scope or complete native text is not unique", () => {
    const build = (extra: Record<string, unknown>, event = hook, row = send) =>
      createTranscriptProjection().build([event], { ...snapshot, ...extra }, [row]).map(item => item.id);
    for (const change of [{ run_id: "other" }, { conversation_id: "other" }, { native_queue_state: "queued" },
      { request_id: second }, { native_queued_message_id: second }, { codex_client_id: second }]) {
      expect(build({ codex_task_queue_states: [{ ...state, ...change }] })).toEqual([id, "s10"]);
    }
    expect(build({ codex_task_queue_states: [state, state] })).toEqual([id, "s10"]);
    expect(build({ user_message_bodies: [body, { ...body, message_id: second }] })).toEqual([id, "s10"]);
    expect(build({}, { ...hook, message_text_truncated: true })).toEqual([id, "s10"]);
    expect(build({}, { ...hook, message_text: "unrelated" })).toEqual([id, "s10"]);
    expect(build({}, hook, { ...send, submitted_text: "different" })).toEqual([id, "s10"]);
    expect(build({}, hook, { ...send, uncertain: true })).toEqual([id, "s10"]);
    expect(build({}, hook, { ...send, attachments: [{ ...image, request_id: second }] })).toEqual([id, "s10"]);
  });
});

describe("Codex queue acceptance in Activity", () => {
  it("shows a queued answer without its native envelope and keeps the answer on consumption", () => {
    const reply = { question: "Which option?", answer: "Two" };
    const queued = { ...receipt, attachments: [], detail: "<native envelope>", question_replies: [reply],
      codex_client_id: client, native_queue_state: "queued" };
    const body = "Which option?\n\nTwo";
    expect(buildTranscript([], summary([queued]))).toMatchObject([{ id, kind: "receipt", body }]);
    const echo = { ...scope, type: "UserPromptSubmit", source: "codex_transcript", codex_client_id: client, at: 6 };
    expect(buildTranscript([echo], summary([{ ...queued, native_queue_state: "consumed" }]))).toMatchObject([
      { id, kind: "user", body, label: "You (answer)", replies: [reply] },
    ]);
  });

  it("keeps one keyed message from pending through the native acknowledgement, snapshot and restart", () => {
    const p = createTranscriptProjection();
    expect(p.build([], scope, [], [], [waiting])).toMatchObject([{ id, outbox: waiting }]);
    // The exact queue acknowledgement can arrive before durable outbox settlement.
    expect(p.build([], summary([receipt]), [], [], [waiting])).toMatchObject([{ id, label: "Accepted into the Codex queue" }]);
    const accepted = [{ id, kind: "receipt", label: "Accepted into the Codex queue", body: text, attachments: [{ request_id: request, index: 0 }] }];
    expect(p.build([], scope, [local])).toMatchObject(accepted);
    expect(p.build([], summary([receipt]), [])).toMatchObject(accepted);
    p.reset();
    expect(p.build([], summary([receipt]), [])).toMatchObject(accepted);
    expect(p.build([], summary([{ ...receipt, codex_client_id: client, native_queue_state: "queued" }]), [])).toMatchObject([{ id, label: "Queued in Codex" }]);
    expect(p.build([], summary([{ ...receipt, native_queue_state: "consumed" }]), [])).toMatchObject([{ id, label: "Received by Codex" }]);
  });

  it("preserves equal accepted text-only messages and manual input independently, including old receipts without client IDs", () => {
    const repeated = { ...receipt, attachments: [], request_id: second, message_id: second, native_queued_message_id: client };
    const nativeEcho = { type: "UserPromptSubmit", seq: 3, at: 6, detail: text };
    const rows = buildTranscript([nativeEcho], summary([receipt, repeated]));
    expect(rows).toMatchObject([{ id, kind: "receipt", body: text }, { id: `local-${second}`, kind: "receipt", body: text }, { kind: "user", body: text }]);
  });

  it("keeps pending rows at their displayed time and uses the native position after consumption", () => {
    const equalClient = "00000005-2222-4444-8888-000000000005";
    const equalFile = { ...file, request_id: second, name: "equal.md" };
    const pending = { ...receipt, codex_client_id: client, native_queue_state: "queued" };
    const consumed = { ...receipt, request_id: second, message_id: second, native_queued_message_id: second,
      codex_client_id: equalClient, at: 6, native_queue_state: "consumed", attachments: [equalFile] };
    const body = (message_id: string, codex_client_id: string) => ({ ...scope, type: "UserMessageBody",
      source: "codex_transcript", message_id, codex_client_id, detail: text });
    const echo = (message_id: string, seq: number) => ({ ...scope, type: "UserPromptSubmit", source: "codex_transcript",
      message_id, seq, at: seq, detail: text });
    const unrelated = Array.from({ length: 16 }, (_, i) => ({ ...echo(`unrelated-${i}`, 10 + 2 * i), detail: `Unrelated ${i + 1}` }));
    const otherEcho = echo("other-original", 9);
    const pendingSummary = { ...summary([pending, consumed]), user_message_bodies: [body("other-original", equalClient)] };
    const displayFile = ({ name, request_id, index, reference }: typeof file) => ({ name, request_id, index, caption: `${reference} ${name}` });
    const p = createTranscriptProjection();
    const checkPending = (events: ActivityEvent[], snapshot: Record<string, unknown>) => {
      const held = p.build(events, snapshot);
      expect(held).toHaveLength(18);
      expect(held[0]).toMatchObject({ id, kind: "receipt", label: "Queued in Codex", body: text, attachments: [displayFile(file)] });
      expect(held[1]).toMatchObject({ id: `local-${second}`, body: text, attachments: [displayFile(equalFile)] });
      expect(held.at(-1)).toMatchObject({ body: "Unrelated 16" });
    };
    checkPending([otherEcho, ...unrelated], pendingSummary);

    const history = [otherEcho, ...unrelated.slice(0, 8), echo("pending-original", 25), ...unrelated.slice(8)];
    const bodies = [...pendingSummary.user_message_bodies, body("pending-original", client)];
    checkPending(history, { ...summary([pending, pending, consumed]), user_message_bodies: bodies });
    const consumedSummary = { ...summary([{ ...pending, native_queue_state: "consumed" }, consumed]),
      user_message_bodies: bodies };
    const checkHistory = () => {
      const settled = p.build(history, consumedSummary);
      expect(settled).toHaveLength(18);
      expect(settled.slice(8, 11)).toMatchObject([{ body: "Unrelated 8" },
        { id, kind: "user", body: text, receipt: "Sent", attachments: [displayFile(file)] }, { body: "Unrelated 9" }]);
      expect(settled.filter(row => row.id === id)).toHaveLength(1);
      expect(settled.at(-1)).toMatchObject({ body: "Unrelated 16" });
    };
    checkHistory();
    p.reset();
    checkHistory();
  });

  it("keeps live Codex queue receipts either side of later-loaded native output by timestamp", () => {
    const first = { ...receipt, codex_client_id: client, native_queue_state: "queued" };
    const newest = { ...receipt, at: 30, detail: "Newest", attachments: [], request_id: second, message_id: second,
      native_queued_message_id: second, codex_client_id: "00000005-2222-4444-8888-000000000005", native_queue_state: "queued" };
    const snapshot = summary([newest, first]);
    const p = createTranscriptProjection();
    const newestLocal = { ...local, id: second, submitted_at: newest.at, text: newest.detail, message_id: second, attachments: [] };
    expect(p.build([], summary([first]), [newestLocal]).map(row => row.id)).toEqual([id, `local-${second}`]);
    const reply = { type: "AgentMessage", source: "codex_transcript", message_id: "reply", at: 20, detail: "Native output" };
    const history = { ...snapshot, provider_messages: [reply] };
    const order = [text, reply.detail, newest.detail];
    expect(p.build([], history, [newestLocal])).toMatchObject(order.map(body => ({ body })));
    expect(p.build([], history)).toMatchObject(order.map(body => ({ body })));
    expect(createTranscriptProjection().build([], history)).toMatchObject(order.map(body => ({ body })));
  });

  it("keeps local-only, unproved and ambiguously owned receipts in their historical order", () => {
    const later = { type: "UserPromptSubmit", seq: 3, at: 8, detail: "Later" };
    const queuedMark = { ...receipt, native_queue_state: "queued" };
    const secondOwner = { ...queuedMark, request_id: second, message_id: second, codex_client_id: second, attachments: [] };
    for (const rows of [
      buildTranscript([later], scope, [local]),
      buildTranscript([later], summary([queuedMark])),
      buildTranscript([later], summary([{ ...queuedMark, codex_client_id: client }, secondOwner])),
      buildTranscript([later], summary([{ ...queuedMark, codex_client_id: client },
        { ...secondOwner, native_queued_message_id: second, codex_client_id: client }])),
    ]) {
      expect(rows[0]).toMatchObject({ id, kind: "receipt", label: "Accepted into the Codex queue" });
      expect(rows.at(-1)).toMatchObject({ body: "Later" });
      expect(rows.some(row => row.kind === "receipt" && row.label === "Queued in Codex")).toBe(false);
    }
  });

  it("places exact consumed bodies at their native times before the journal echoes arrive", () => {
    const otherClient = "00000005-2222-4444-8888-000000000005";
    const fileReceipt = { ...receipt, codex_client_id: client, native_queue_state: "consumed" };
    const otherReceipt = { ...fileReceipt, request_id: second, message_id: second, native_queued_message_id: second,
      codex_client_id: otherClient, at: 6, attachments: [] };
    const nativeBody = (codex_client_id: string, at: number) => ({ type: "UserMessageBody", source: "codex_transcript",
      agent_id: "", conversation_id: scope.conversation_id, message_id: `codex-client:${codex_client_id}`,
      codex_client_id, at, detail: "Native text including private attachment path" });
    const fileBody = nativeBody(client, 180), otherBody = nativeBody(otherClient, 240);
    const s = { ...summary([fileReceipt, otherReceipt]), user_message_bodies: [fileBody, otherBody] };
    const before = { type: "AgentMessage", seq: 1, at: 120, detail: "Earlier native reply" };
    const between = { type: "AgentMessage", seq: 3, at: 210, detail: "Intervening native reply" };
    const echo = { ...fileBody, ...scope, type: "UserPromptSubmit", seq: 4, at: 220 };
    const expected = [{ kind: "agent", body: before.detail },
      { id, kind: "user", at: timeText(fileBody.at), body: text, receipt: "Sent", attachments: [{ request_id: request, index: 0, name: file.name }] },
      { kind: "agent", body: between.detail }, { id: `local-${second}`, kind: "user", at: timeText(otherBody.at), body: text }];
    const p = createTranscriptProjection();
    expect(p.build([before, between], s)).toMatchObject(expected);
    expect(p.build([before, between, echo], s)).toMatchObject(expected);
    p.reset();
    expect(p.build([before, between], s)).toMatchObject(expected);
  });

  it("joins a consumed queue item to its journal hook by the native turn, even after a long wait", () => {
    const turn = "00000006-2222-4444-8888-000000000006";
    const item = "00000007-2222-4444-8888-000000000007";
    const durable = { ...receipt, attachments: [], codex_client_id: client, native_queue_state: "consumed" };
    const hook = { type: "UserPromptSubmit", seq: 10, at: 800, run_id: scope.run_id, codex_activity_turn: turn,
      detail: text, message_text: text, message_text_truncated: false };
    const body = { type: "UserMessageBody", source: "codex_transcript", conversation_id: scope.conversation_id,
      message_id: item, codex_client_id: client, codex_activity_turn: turn, at: 800.03, detail: text, message_text_truncated: false };
    const snapshot = { ...summary([durable]), user_message_bodies: [body], message_events: [hook] };
    const expected = [{ id, kind: "user", body: text, receipt: "Sent", at: timeText(body.at) }];
    const p = createTranscriptProjection();
    expect(p.build([], summary([{ ...durable, native_queue_state: "queued" }]))).toMatchObject([{ id, kind: "receipt" }]);
    expect(p.build([hook], snapshot)).toMatchObject(expected);
    expect(buildTranscript([], snapshot)).toMatchObject(expected);
    const separate = { ...body, message_id: `codex-client:${client}` };
    expect(buildTranscript([], { ...snapshot, user_message_bodies: [separate] })).toMatchObject(expected);
    p.reset();
    expect(p.build([], { ...snapshot, message_events: [] })).toMatchObject(expected);
    expect(p.build([hook], snapshot)).toMatchObject(expected);
    const manual = { ...hook, seq: 9, codex_activity_turn: second };
    expect(buildTranscript([manual, hook], snapshot).map(row => row.id)).toEqual(["s9", id]);
    const nextClient = "00000008-2222-4444-8888-000000000008";
    const nextTurn = "00000009-2222-4444-8888-000000000009";
    const again = { ...durable, request_id: second, message_id: second, codex_client_id: nextClient,
      native_queued_message_id: "00000010-2222-4444-8888-000000000010" };
    const both = { ...summary([durable, again]), message_events: [hook, { ...hook, seq: 11, at: 900, codex_activity_turn: nextTurn }],
      user_message_bodies: [body, { ...body, at: 900.03, codex_activity_turn: nextTurn, codex_client_id: nextClient,
        message_id: `codex-client:${nextClient}` }] };
    expect(buildTranscript([], both).map(row => row.id)).toEqual([id, `local-${second}`]);
    const distinct = (changes: Partial<ActivityEvent>) => buildTranscript([{ ...hook, ...changes }],
      { ...snapshot, message_events: [] });
    for (const change of [{ run_id: "other" }, { conversation_id: "other" }, { message_text: "Another prompt" },
      { message_text_truncated: true }, { codex_activity_turn: undefined }, { codex_terminal_request_id: second },
      { message_id: "other" }]) expect(distinct(change)).toHaveLength(2);
    expect(buildTranscript([{ ...hook, seq: 11 }], snapshot)).toHaveLength(3);
    expect(buildTranscript([], { ...snapshot, user_message_bodies: [body, { ...body, message_id: second, codex_client_id: second }] })).toHaveLength(2);
    for (const change of [{ codex_activity_turn: undefined }, { codex_activity_turn: second }, { message_text_truncated: true }]) {
      expect(buildTranscript([], { ...snapshot, user_message_bodies: [{ ...body, ...change }] })).toHaveLength(2);
    }
  });

  it("requires a unique timed own body and leaves contradictory echoes untouched", () => {
    const durable = { ...receipt, codex_client_id: client, native_queue_state: "consumed" };
    const body = { type: "UserMessageBody", source: "codex_transcript", conversation_id: scope.conversation_id,
      message_id: `codex-client:${client}`, codex_client_id: client, at: 20, detail: text };
    const s = { ...summary([durable]), user_message_bodies: [body] };
    const fallback = (snapshot: Record<string, unknown>, events: ActivityEvent[] = []) => {
      expect(buildTranscript(events, snapshot).filter(row => row.id === id)).toMatchObject([{ kind: "receipt" }]);
    };
    for (const changed of [
      { at: undefined }, { at: NaN }, { at: Infinity }, { at: 0 }, { message_id: "" },
      { source: "other" }, { codex_client_id: second }, { conversation_id: "other" }, { run_id: "other" },
      { agent_id: "child" }, { inherited_from: "old" }, { origin: "task_notification" }, { turn_origin: "keep_warm" },
    ]) fallback({ ...s, user_message_bodies: [{ ...body, ...changed }] });
    for (const duplicate of [body, { ...body, message_id: "another" }, { ...body, codex_client_id: second }]) {
      fallback({ ...s, user_message_bodies: [body, duplicate] });
    }
    for (const native_queue_state of ["queued", undefined]) {
      fallback({ ...s, codex_queued_messages: [{ ...durable, native_queue_state }] });
    }
    const echo = { ...scope, type: "UserPromptSubmit", source: "codex_transcript", seq: 1, at: 21, message_id: body.message_id,
      detail: text };
    for (const changed of [{ codex_client_id: second }, { run_id: "other" }, { conversation_id: "other" },
      { source: "other" }, { inherited_from: "old" }, { attachment_request_id: second }]) fallback(s, [{ ...echo, ...changed }]);
    fallback(s, [echo, { ...echo, seq: 2 }]);
    const unrelated = { ...echo, message_id: "another" };
    expect(buildTranscript([unrelated], s)).toMatchObject([{ id, kind: "user", body: text }, { id: "s1", kind: "user", body: text }]);
  });

  it("transfers a receipt and files to one exactly bound turn with the same display key", () => {
    const durable = { ...receipt, codex_client_id: client };
    const body = { type: "UserMessageBody", source: "codex_transcript", conversation_id: "c",
      message_id: "item-id", codex_client_id: client, detail: text };
    const echo = { ...scope, type: "UserPromptSubmit", seq: 4, at: 7, source: "codex_transcript", message_id: "item-id", detail: "raw native text" };
    const unrelated = { ...echo, seq: 3, at: 6, message_id: "another", detail: text };
    const s = { ...summary([durable]), user_message_bodies: [body] };
    expect(buildTranscript([unrelated, echo], s)).toMatchObject([{ kind: "user", body: text }, { id, kind: "user", body: text, receipt: "Sent", attachments: [{ name: file.name }] }]);
    for (const wrong of [{ ...echo, conversation_id: "other" }, { ...echo, inherited_from: "other" }, { ...echo, source: "other" }]) {
      expect(buildTranscript([wrong], s).filter(i => i.kind === "receipt")).toMatchObject([{ id, body: text }]);
    }
    const ambiguous = { ...s, user_message_bodies: [body, { ...body, message_id: "another" }] };
    expect(buildTranscript([unrelated, echo], ambiguous).filter(i => i.kind === "receipt")).toHaveLength(1);
  });

  it("rejects invalid proofs, retains tool boundaries and keeps legacy file matching off these receipts", () => {
    const bad = [{ ...receipt, source: "other" }, { ...receipt, run_id: "other" }, { ...receipt, request_id: native },
      { ...receipt, native_queued_message_id: "" }, { ...receipt, attachments: [{ ...file, index: 1 }] }];
    expect(buildTranscript([], summary(bad))).toEqual([]);
    const tool = { type: "PostToolUse", seq: 1, at: 4 };
    expect(buildTranscript([tool, { ...tool, seq: 2, at: 7 }], summary([receipt])).map(i => i.kind)).toEqual(["tool", "receipt", "tool"]);
    const raw = '[File #1] (Read the attached file at "/tmp/attachments/message-test/01-notes.md")';
    const fileReceipt = { ...receipt, codex_outbox: true, submitted_text: raw };
    expect(buildTranscript([{ type: "UserPromptSubmit", detail: raw }], { ...summary([receipt]), attachment_messages: [fileReceipt] })
      .find(i => i.kind === "user")).toMatchObject({ body: raw, attachments: undefined });
  });
});
