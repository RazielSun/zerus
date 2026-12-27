import { describe, expect, it } from "vitest";
import type { ActivityEvent, LocalMessage } from "../../types";
import { buildTranscript, createActivityProjections, createTranscriptProjection } from "./transcript";

const id = "00000000-0000-4000-8000-000000000022";
const scope = { run_id: "run", conversation_id: "conversation" };
const audio = { request_id: id, index: 0, duration_ms: 4224 };
const voice = { ...scope, id, created_at: 100, revision: 2, state: "transcribing", audio };
const row = { source: "hgs_voice", type: "UserMessage", message_id: id, request_id: id, at: 100, detail: "", voice };
const local: LocalMessage = { ...scope, id: "voice-" + id, submitted_at: 100, source: row.source, message_id: id,
  status: "sent", voice, text: "", attachments: [audio], error: "", uncertain: false, submitted_text: null };
const sent = { ...row, detail: "Proceed", voice: { ...voice, state: "submitted", transcript: "Proceed", revision: 6,
  native_binding: { journal_seq: 123 } } };
const prompt = { ...scope, seq: 123, at: 105, type: "UserPromptSubmit", detail: "Proceed", codex_terminal_request_id: id };
const base = { ...scope, agent: "codex" };
const history = { ...base, voice_messages: [sent] };
const player = { kind: "media", media: "voice", id: "v" + id, durationMs: 4224, file: { request_id: id, index: 0 } };

describe("Activity recording handoff", () => {
  it("keeps a first recording on its own unbound run until the host supplies the bound row", () => {
    const p = createTranscriptProjection();
    const first = { ...row, voice: { ...voice, conversation_id: "", first_session_id: "session" } };
    const pending = { ...base, session_id: "session", conversation_id: null, voice_messages: [first] };
    expect(p.build([], pending)).toMatchObject([{ ...player, state: "transcribing" }]);
    expect(p.build([], { ...pending, run_id: "other" })).toEqual([]);
    expect(p.build([], { ...pending, session_id: "other" })).toEqual([]);
    expect(p.build([], pending)).toHaveLength(1);
    expect(p.build([prompt], history)).toMatchObject([{ ...player, state: "submitted" }]);
    expect(p.build([], { ...pending, voice_messages: [] })).toEqual([]);
  });
  it("uses the Codex turn proof for a direct clip without treating the label as a transcript", () => {
    const turn = "00000000-0000-4000-8000-000000000033";
    const native_binding = { provider_source: "codex_transcript", provider_message_id: "native-id", turn_id: turn };
    const direct = { ...base, voice_messages: [{ ...row, voice: { ...voice, direct_audio: true, state: "submitted", native_binding } }] };
    const event = { ...scope, type: "UserPromptSubmit", seq: 5, at: 101, detail: "[Voice message]", codex_activity_turn: turn };
    expect(buildTranscript([event], direct)).toMatchObject([player]);
    expect(buildTranscript([{ ...event, codex_activity_turn: "other" }], direct)).toHaveLength(2);
    expect(buildTranscript([{ ...event, detail: "Typed instead" }], direct)).toHaveLength(2);
  });
  it("keeps the original between composer retirement, inspection, a stale revision and the native echo", () => {
    const p = createTranscriptProjection();
    expect(p.build([], base, [local])).toMatchObject([{ ...player, state: "transcribing" }]);
    expect(p.build([], base)).toMatchObject([player]);
    expect(p.build([], { ...base, voice_messages: [row] })).toMatchObject([player]);
    expect(p.build([prompt], history, [local])).toMatchObject([{ ...player, state: "submitted", transcript: "Proceed" }]);
    expect(p.build([prompt], { ...base, voice_messages: [row] })).toMatchObject([{ ...player, state: "submitted" }]);
    expect(p.build([], { ...base, conversation_id: "next" })).toEqual([]);
  });

  it("keeps the recording at capture time on reopen and leaves an identical typed prompt alone", () => {
    const typed = { ...prompt, seq: 122, at: 102, codex_terminal_request_id: undefined };
    for (const project of [buildTranscript, createTranscriptProjection().build]) {
      const summary = { ...history, message_events: [prompt] };
      expect(project([typed], summary)).toMatchObject([player, { kind: "user", body: "Proceed" }]);
      expect(project([typed, prompt], summary)).toMatchObject([player, { kind: "user", body: "Proceed" }]);
    }
  });

  it("can identify the exact Codex receipt before the host adds the journal binding", () => {
    const summary = { ...base, voice_messages: [{ ...sent, voice: { ...sent.voice, native_binding: undefined } }] };
    expect(buildTranscript([prompt], summary)).toMatchObject([player]);
    expect(buildTranscript([{ ...prompt, codex_terminal_request_id: undefined }], summary)).toHaveLength(2);
  });

  it("leaves unproved, conflicting and independently attached messages visible", () => {
    for (const patch of [{ seq: 124 }, { run_id: "other" }, { conversation_id: "other" },
      { codex_terminal_request_id: "other" }, { detail: "Other" }, { attachments: [audio] },
      { inherited_from: "parent" }, { delivery_state: "queued" }]) {
      const items = buildTranscript([{ ...prompt, ...patch } as ActivityEvent], history);
      expect(items.some(i => i.kind === "user")).toBe(true);
    }
    const other = { ...sent, request_id: "second", message_id: "second", voice: { ...sent.voice,
      id: "second", audio: { ...audio, request_id: "second" } } };
    expect(buildTranscript([prompt], { ...base, voice_messages: [sent, other] })).toHaveLength(3);
  });

  it("preserves OpenCode's live queue controls until the bound prompt is accepted", () => {
    const native_binding = { provider_source: "opencode_native", provider_message_id: "msg_bound" };
    const summary = { ...base, agent: "opencode", voice_messages: [{ ...sent, voice: { ...sent.voice, native_binding } }] };
    const native = { type: "UserPromptSubmit", source: "opencode_native", message_id: "msg_bound", detail: "Proceed", at: 106 };
    for (const delivery_state of ["queued", "not_delivered"]) {
      expect(buildTranscript([{ ...native, delivery_state }], summary)).toMatchObject([player, { inbox: { state: delivery_state } }]);
    }
    expect(buildTranscript([native], summary)).toMatchObject([player]);
    expect(buildTranscript([{ ...native, message_id: "msg_other" }], summary)).toHaveLength(2);
    const both = { ...sent.voice, native_binding: { ...native_binding, journal_seq: 123 } };
    expect(buildTranscript([native], { ...summary, voice_messages: [{ ...sent, voice: both }] })).toMatchObject([player]);
  });

  it("bounds the handoff to the latest 100 recordings and drops them on reset", () => {
    const p = createTranscriptProjection();
    const recordings = Array.from({ length: 101 }, (_, i) => {
      const key = "recording-" + i;
      return { ...row, request_id: key, message_id: key, voice: { ...voice, created_at: i + 1,
        id: key, audio: { ...audio, request_id: key } } };
    });
    p.build([], { ...base, voice_messages: recordings.slice(0, 100) });
    const items = p.build([], { ...base, voice_messages: recordings.slice(100) });
    expect(items).toHaveLength(100);
    expect(items[0].id).toBe("vrecording-1");
    expect(items[99].id).toBe("vrecording-100");
    p.reset();
    expect(p.build([], base)).toEqual([]);
  });

  it("keeps failed recordings, handles video, and does not carry media into another view", () => {
    const project = createActivityProjections();
    const video = { ...audio, index: 1 };
    const failed = { ...voice, video, state: "failed", error: "No speech" };
    expect(project(false, "A", [], { ...base, voice_messages: [{ ...row, voice: failed }] }))
      .toMatchObject([{ kind: "media", media: "video", file: { request_id: id, index: 1 }, error: failed.error }]);
    expect(project(true, "child", [], base)).toEqual([]);
    expect(project(false, "B", [], base)).toEqual([]);
    expect(buildTranscript([], { ...base, voice_messages: [null, {}, { ...row, request_id: "other" },
      { ...row, voice: { ...voice, conversation_id: "other" } }, { ...row, voice: { ...voice, audio: { ...audio, index: 1 } } }] })).toEqual([]);
  });
});
