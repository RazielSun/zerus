import { describe, expect, it, vi } from "vitest";
import { createVoice, type VoiceOut, type VoicePort, type VoiceShown } from "./voice";
import { mediaPlayback } from "./mediaPlayback";

const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
const context = { handle: 1, key: "peer\ncodex/sample-project/review", visible: true };
const stale = "The voice composer is not current.";
const shown = (extra: Partial<VoiceShown> = {}) => ({ key: context.key, id: "recording-1", state: "preview", ...extra } as VoiceShown);
function setup() {
  let receive!: (event: VoiceOut) => void, frame!: (bytes: Uint8Array) => void;
  const port: VoicePort = {
    open: vi.fn(async (_owner, out, jpeg) => { receive = out; frame = jpeg; }),
    input: vi.fn(async () => {}), close: vi.fn(async () => {}), remember: vi.fn(), notice: vi.fn(),
  };
  const store = createVoice(port, "private-owner");
  return { store, port, out: (event: VoiceOut) => receive(event), frame: (bytes: Uint8Array) => frame(bytes) };
}

describe("the main session's voice driver", () => {
  it("identifies a failed background send without changing the open editor", async () => {
    const a = setup();
    a.store.follow(context); await tick();
    a.out({kind:"shown", shown:shown()});
    a.out({kind:"background_failure", session:"original", detail:"could not transcribe"});
    expect(a.port.notice).toHaveBeenCalledWith("original\ncould not transcribe");
    expect(a.store.shown()?.key).toBe(context.key);
    await a.store.close();
  });

  it("prioritizes the latest composer when the old selection fails during a switch", async () => {
    const a = setup();
    let reject!: (reason: string) => void;
    vi.mocked(a.port.input).mockImplementationOnce(() => new Promise((_, no) => { reject=no; }));
    a.store.follow(context); await tick();
    a.store.follow({...context, key:"intermediate", handle:2});
    const latest = {...context, key:"current", handle:3};
    a.store.follow(latest);
    reject(stale); await tick();
    expect(vi.mocked(a.port.input).mock.calls.map(([,handle])=>handle)).toEqual([1,3]);
    expect(a.store.error()).toBe("");
    a.out({kind:"shown", shown:shown({key:latest.key, voice_enabled:true})});
    a.out({kind:"shown", shown:shown({key:context.key, voice_enabled:false})});
    expect(a.store.shown()?.voice_enabled).toBe(true);
    await a.store.close();
  });

  it("rebinds an unchanged existing session and clears a transient error without user input", async () => {
    vi.useFakeTimers();
    try {
      const a = setup();
      vi.mocked(a.port.input).mockRejectedValueOnce(stale).mockRejectedValueOnce(new Error(stale));
      a.store.follow(context); await tick();
      expect(a.store.error()).toBe("Waiting for the session…");
      await vi.advanceTimersByTimeAsync(500);
      expect(vi.mocked(a.port.input).mock.calls.map(([,handle,c])=>[handle,c.kind]))
        .toEqual([[1,"update"],[1,"update"],[1,"update"]]);
      expect(a.store.error()).toBe("");
      expect(a.port.notice).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(10000);
      expect(a.port.input).toHaveBeenCalledTimes(3);
      await a.store.close();
    } finally { vi.useRealTimers(); }
  });

  it("bounds reconnect attempts, then accepts a fresh identical snapshot", async () => {
    vi.useFakeTimers();
    try {
      const a = setup();
      vi.mocked(a.port.input).mockRejectedValue(stale);
      a.store.follow(context); await tick();
      await vi.advanceTimersByTimeAsync(60000);
      expect(a.port.input).toHaveBeenCalledTimes(6);
      vi.mocked(a.port.input).mockResolvedValue(undefined);
      a.store.follow({...context}); await tick();
      expect(a.port.input).toHaveBeenCalledTimes(7);
      expect(a.store.error()).toBe("");
      await a.store.close();
    } finally { vi.useRealTimers(); }
  });

  it("cancels delayed updates on a new handle, a hidden view or close", async () => {
    vi.useFakeTimers();
    try {
      const a = setup();
      vi.mocked(a.port.input).mockRejectedValue(stale);
      a.store.follow(context); await tick();
      a.store.follow({...context, handle:2, visible:false}); await tick();
      await vi.advanceTimersByTimeAsync(6000);
      a.store.follow({...context, handle:2}); await tick();
      await a.store.close();
      await vi.advanceTimersByTimeAsync(6000);
      expect(vi.mocked(a.port.input).mock.calls.map(([,handle])=>handle)).toEqual([1,2,2]);
    } finally { vi.useRealTimers(); }
  });

  it("refreshes only the binding after a stale action and surfaces unrelated errors", async () => {
    const a = setup();
    a.store.follow(context); await tick();
    vi.mocked(a.port.input).mockRejectedValueOnce(stale);
    await a.store.input({kind:"send"}); await tick();
    expect(vi.mocked(a.port.input).mock.calls.map(([, , command]) => command.kind)).toEqual(["update","send","update"]);
    expect(a.port.notice).toHaveBeenCalledExactlyOnceWith("The session changed before Zerus could apply the voice action.");
    vi.mocked(a.port.input).mockRejectedValueOnce("Voice driver unavailable");
    a.store.follow({...context, revision:"new"}); await tick();
    expect(a.store.error()).toBe("Voice driver unavailable");
    a.store.follow({...context, revision:"newer"}); await tick();
    expect(a.store.error()).toBe("");
    await a.store.close();
  });

  it("expires exactly once, three seconds after the first view of this attempt", async () => {
    vi.useFakeTimers();
    try {
      const a = setup(); a.store.follow(context); await tick();
      const view = shown({countdown: 12});
      a.out({kind:"shown", shown:view});
      expect(a.store.sendSeconds()).toBe(3);
      await vi.advanceTimersByTimeAsync(1000);
      expect(a.store.sendSeconds()).toBe(2);
      await vi.advanceTimersByTimeAsync(1000);
      a.out({kind:"shown", shown:{...view}});
      expect(a.store.sendSeconds()).toBe(1);
      a.store.follow({...context, visible:false}); await tick();
      vi.mocked(a.port.input).mockClear();
      await vi.advanceTimersByTimeAsync(999);
      expect(a.port.input).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(1);
      expect(a.store.sendSeconds()).toBe(0);
      expect(a.port.input).toHaveBeenCalledExactlyOnceWith("private-owner",1,{kind:"countdown_elapsed",ticket:12});
      await vi.advanceTimersByTimeAsync(4000);
      expect(a.port.input).toHaveBeenCalledTimes(1);
      await a.store.close();
    } finally { vi.useRealTimers(); }
  });

  it.each(["stop","discard","play","move","close"] as const)("cancels the timer on %s without waiting for IPC", async action => {
    vi.useFakeTimers();
    try {
      const a = setup(); a.store.follow(context); await tick();
      a.out({kind:"shown",shown:shown({countdown: 9})});
      await vi.advanceTimersByTimeAsync(2999);
      if (action==="move") a.store.follow({...context, key:"other", handle:2});
      else if (action==="close") await a.store.close();
      else if (action==="play") void a.store.input({kind:"playing",playing:true});
      else if (action==="stop") a.store.stopCountdown();
      else void a.store.input({kind:"discard"});
      await vi.advanceTimersByTimeAsync(4000);
      expect(vi.mocked(a.port.input).mock.calls.some(([, , input])=>input.kind==="countdown_elapsed")).toBe(false);
      if (action!=="close") await a.store.close();
    } finally { vi.useRealTimers(); }
  });

  it("the notice chip opens the microphone recovery or the notice as it read, and a session change drops it", async () => {
    const a = setup(); a.store.follow(context); await tick();
    a.store.openNotice();
    expect(a.store.notice()).toBeUndefined();
    a.out({ kind: "shown", shown: shown({ notice_visible: true, notice_permission: true, notice_label: "Microphone access", notice_detail: "Microphone access was denied." }) });
    a.store.openNotice();
    expect(a.store.permission()).toBe(true);
    expect(a.store.notice()).toBeUndefined();
    a.store.closePermission();
    a.out({ kind: "shown", shown: shown({ notice_visible: true, notice_label: "Voice notice", notice_detail: "The voice recording is invalid." }) });
    a.store.openNotice();
    expect(a.store.permission()).toBe(false);
    expect(a.store.notice()).toBe("The voice recording is invalid.");
    a.out({ kind: "shown", shown: shown({ notice_visible: false, notice_detail: "" }) });
    expect(a.store.notice(), "the open notice keeps its text, as Qt's modal does").toBe("The voice recording is invalid.");
    a.store.closeNotice();
    expect(a.store.notice()).toBeUndefined();
    a.out({ kind: "shown", shown: shown({ notice_visible: true, notice_detail: "The voice recording is invalid." }) });
    a.store.openNotice();
    a.store.follow({ ...context, handle: 2, key: "peer\ncodex/sample-project/next" }); await tick();
    expect(a.store.notice()).toBeUndefined();
    await a.store.close();
  });
  it("recording cancels a pending Activity player before its read can autoplay", async () => {
    const stop = vi.fn(), pending = mediaPlayback.take(stop);
    const a = setup(); a.store.follow(context); await tick();
    a.out({ kind: "pause_messages" });
    expect(stop).toHaveBeenCalledTimes(1);
    expect(pending.current()).toBe(false);
    await a.store.close();
  });
  it("opens once, coalesces contexts and never adopts a stale session's view", async () => {
    const a = setup();
    a.store.follow(context); a.store.follow({ ...context }); await tick();
    expect(a.port.open).toHaveBeenCalledTimes(1);
    expect(a.port.input).toHaveBeenCalledExactlyOnceWith("private-owner", 1, { kind: "update", input_visible: true });
    a.out({ kind: "shown", shown: shown() }); expect(a.store.shown()?.id).toBe("recording-1");
    a.store.follow({ ...context, handle: 2, key: "peer\ncodex/sample-project/next" }); await tick();
    expect(a.store.shown()).toBeUndefined();
    a.out({ kind: "shown", shown: shown() }); expect(a.store.shown()).toBeUndefined();
    expect(a.port.open).toHaveBeenCalledTimes(1);
    await a.store.close(); expect(a.port.close).toHaveBeenCalledExactlyOnceWith("private-owner");
  });
  it("holds only the newest pending context while the native open is in flight", async () => {
    const a = setup(); let ready!: () => void;
    vi.mocked(a.port.open).mockImplementationOnce(() => new Promise((resolve) => { ready = resolve; }));
    a.store.follow(context); a.store.follow({ ...context, handle: 2 }); a.store.follow({ ...context, handle: 3 });
    ready(); await tick();
    expect(a.port.input).toHaveBeenCalledExactlyOnceWith("private-owner", 3, { kind: "update", input_visible: true });
  });
  it("never retries an uncertain Send, and keeps its explicit Check as another user action", async () => {
    const a = setup(); a.store.follow(context); await tick();
    vi.mocked(a.port.input).mockRejectedValueOnce("The answer is uncertain");
    await a.store.input({ kind: "send" }); await tick();
    expect(a.port.input).toHaveBeenCalledTimes(2);
    expect(a.port.notice).toHaveBeenCalledExactlyOnceWith("The answer is uncertain");
    a.out({ kind: "shown", shown: shown({ state: "uncertain", send_label: "Check message" }) });
    expect(a.store.shown()?.send_label).toBe("Check message");
    expect(a.port.input).toHaveBeenCalledTimes(2);
    await a.store.input({ kind: "send" }); expect(a.port.input).toHaveBeenCalledTimes(3);
  });
  it("returns an exact confirmation ticket, drops old dialogs, and remembers only explicit profile outputs", async () => {
    const a = setup(); a.store.follow(context); await tick(); a.out({ kind: "shown", shown: shown() });
    a.out({ kind: "ask", ask: { kind: "discard", session: "codex/sample-project/review", ticket: 7 } });
    a.store.confirm(true); await tick();
    expect(a.port.input).toHaveBeenLastCalledWith("private-owner", 1, { kind: "confirm", ticket: 7, confirmed: true });
    const profile = { machine_id: "machine-1", profile_id: "profile-1", profile_revision: 3 };
    a.out({ kind: "remember_profile", profile }); expect(a.port.remember).toHaveBeenCalledExactlyOnceWith(profile);
    a.store.follow({ ...context, handle: 2, key: "new" }); await tick();
    a.out({ kind: "ask", ask: { kind: "cold_cache", warning: "Old warning", ticket: 8 } }); await tick();
    expect(a.store.ask()).toBeUndefined();
    expect(a.port.input).toHaveBeenLastCalledWith("private-owner", 2, { kind: "confirm", ticket: 8, confirmed: false });
  });
  it("keeps only the latest frame of the current video and ignores outputs after closing", async () => {
    const a = setup(); a.store.follow(context); await tick();
    a.out({ kind: "shown", shown: shown({ video_preview: true, state: "recording" }) });
    a.frame(new Uint8Array([1])); a.frame(new Uint8Array([2])); expect(a.store.frame()).toEqual(new Uint8Array([2]));
    a.out({ kind: "shown", shown: shown({ video_preview: true, state: "preview" }) });
    a.frame(new Uint8Array([3]));
    expect(a.store.frame()).toBeUndefined();
    a.out({ kind: "shown", shown: shown({ video_preview: true, state: "recording" }) });
    expect(a.store.frame()).toBeUndefined();
    a.out({ kind: "permission_recovery" }); expect(a.store.permission()).toBe(true);
    a.store.closePermission(); expect(a.store.permission()).toBe(false);
    await a.store.close(); a.frame(new Uint8Array([3])); a.out({ kind: "shown", shown: shown() });
    expect(a.store.frame()).toBeUndefined(); expect(a.store.shown()).toBeUndefined();
  });
  it("stops private capture on losing the composer, without a send or automatic reopening", async () => {
    const a = setup(); a.store.follow(context); await tick(); a.store.follow(undefined); await tick();
    expect(a.port.input).toHaveBeenLastCalledWith("private-owner", 1, { kind: "stop", forget_send: true });
    expect(a.port.open).toHaveBeenCalledTimes(1);
    await a.store.close();
  });
});
