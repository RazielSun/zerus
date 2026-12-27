// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";

vi.mock("../../bridge", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../bridge")>()), voiceVideo: vi.fn(async () => ({ available: true, reason: null })),
  voicePermission: vi.fn(async () => ({ text: "Allow Zerus to use the microphone in System Settings.", can_open: false })),
}));

import { VoicePreview, VoiceToolbar } from "./VoiceControls";
import { createVoice, type SessionVoice, type VoiceOut, type VoiceShown } from "../../store/voice";
import { setExtensionEnabled } from "../../extensions/registry";
import { settingsReady } from "../../store/settings";
import { voiceVideo } from "../../bridge";

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); });

const recording = (icon: "send" | "stop"): Partial<VoiceShown> => ({
  key: "draft", id: "rec-1", state: "recording", recording: true, stop_preview: true, voice_enabled: true,
  voice_icon: icon, voice_label: icon === "send" ? "Send recording" : "Stop", voice_detail: "", mode_enabled: false,
  cancel_visible: true, notice_visible: false, notice_label: "", notice_detail: "",
});

function mount(initial: Partial<VoiceShown>) {
  const [shown, setShown] = createSignal<VoiceShown | undefined>(initial as VoiceShown);
  const input = vi.fn(async () => {});
  const openNotice = vi.fn();
  const voice = { shown, input, openNotice, error: () => undefined } as unknown as SessionVoice;
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(VoiceToolbar, { voice, hasAudio: false, children: null }), host);
  const button = (label: string) => [...host.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes(label));
  const control = (label: string) => host.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`);
  return { input, openNotice, setShown, button, control };
}

it("keeps Stop and trash visible during automatic capture without opening a menu", () => {
  const { input, control } = mount(recording("send"));
  control("Stop and preview")!.click();
  expect(input).toHaveBeenCalledExactlyOnceWith({ kind: "stop", forget_send: false });
  control("Cancel recording")!.click();
  expect(input).toHaveBeenLastCalledWith({ kind: "discard" });
});

it("keeps trash visible without a second Stop in review mode", () => {
  const { setShown, control } = mount(recording("stop"));
  expect(control("Stop and preview")).toBeNull();
  expect(control("Cancel recording")).toBeTruthy();
  setShown({ ...recording("send"), state: "preview", recording: false, stop_preview: false, cancel_visible:false } as VoiceShown);
  expect(control("Cancel recording")).toBeNull();
});

const idle = (notice: Partial<VoiceShown>): Partial<VoiceShown> => ({
  ...recording("stop"), state: "idle", recording: false, stop_preview: false, cancel_visible: false,
  notice_visible: true, notice_label: "Voice notice", notice_detail: "The voice recording is invalid.", ...notice,
});

it("disables idle recording and its probe without stranding a live capture or notice", async () => {
  await settingsReady;
  await setExtensionEnabled("composer.recording", false);
  vi.mocked(voiceVideo).mockClear();
  try {
    const { button, control, setShown, openNotice, input } = mount(idle({ notice_visible: false }));
    expect(button("Voice")).toBeUndefined();
    expect(voiceVideo).not.toHaveBeenCalled();
    await setExtensionEnabled("composer.recording", true);
    expect(voiceVideo).toHaveBeenCalledOnce();
    expect(button("Voice")).toBeDefined();
    setShown(recording("send") as VoiceShown);
    const stop = control("Stop and preview")!;
    await setExtensionEnabled("composer.recording", false);
    expect(control("Stop and preview")).toBe(stop);
    expect(input).not.toHaveBeenCalled();
    stop.click();
    expect(input).toHaveBeenCalledExactlyOnceWith({ kind: "stop", forget_send: false });
    setShown(idle({}) as VoiceShown);
    button("Voice notice")!.click();
    expect(openNotice).toHaveBeenCalledOnce();
    setShown(idle({ notice_visible: false }) as VoiceShown);
    expect(button("Voice")).toBeUndefined();
    await setExtensionEnabled("composer.recording", true);
    expect(voiceVideo).toHaveBeenCalledTimes(2);
    expect(button("Voice")).toBeDefined();
  } finally { await setExtensionEnabled("composer.recording", true); }
});

it("the notice chip is a button that opens the notice (Qt SpeechComposer::showResult)", () => {
  const { openNotice, button, setShown, input } = mount(idle({ notice_visible: false }));
  const record = button("Voice");
  expect(record).toBeDefined();
  setShown(idle({}) as VoiceShown);
  const chip = button("Voice notice");
  expect(chip).toBe(record);
  expect(chip?.getAttribute("aria-haspopup")).toBe("dialog");
  expect(chip?.title).toBe("The voice recording is invalid.");
  chip!.click();
  expect(openNotice).toHaveBeenCalledTimes(1);
  expect(input).not.toHaveBeenCalled();
});

const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
async function previewWith(notice: Partial<VoiceShown>) {
  let out!: (event: VoiceOut) => void;
  const input = vi.fn(async () => {});
  const voice = createVoice({
    open: vi.fn(async (_owner, receive) => { out = receive; }), input, close: vi.fn(async () => {}),
    remember: vi.fn(), notice: vi.fn(),
  }, "private-owner");
  voice.follow({ handle: 1, key: "draft", visible: true }); await tick();
  out({ kind: "shown", shown: { preview: null, video_preview: false, ...idle(notice) } as VoiceShown });
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(VoicePreview, { voice }), host);
  const dialog = host.querySelector("dialog")!;
  const button = (label: string) => [...dialog.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === label);
  return { voice, dialog, button, input, host };
}

it("keeps the video duration and puts the clickable countdown in Stop", async () => {
  const { host, input, voice } = await previewWith({
    state:"preview", video_preview:true, preview:"Video 0:09", countdown:17, send_enabled:false, providers:[],
  });
  try {
    const panel = host.querySelector(".cmp-voice-preview")!;
    expect(panel.querySelector(".muted")?.textContent).toBe("Video 0:09");
    const button = panel.querySelector<HTMLButtonElement>("button.vm-countdown")!;
    expect(button.disabled).toBe(false);
    expect(button.textContent).toContain("Stop");
    input.mockClear();
    button.querySelector<HTMLElement>(".vm-clock")!.click();
    await tick();
    expect(input).toHaveBeenCalledExactlyOnceWith("private-owner",1,{kind:"stop",forget_send:false});
  } finally { await voice.close(); }
});

it("opens the full notice in a Voice message dialog with Close", async () => {
  const { voice, dialog, button } = await previewWith({});
  expect(dialog.open).toBe(false);
  voice.openNotice(); await tick();
  expect(dialog.open).toBe(true);
  expect(dialog.querySelector("h2")?.textContent).toBe("Voice message");
  expect(dialog.querySelector(".confirm-body")?.textContent).toBe("The voice recording is invalid.");
  expect([...dialog.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Close", "Retry recording"]);
  button("Close")!.click(); await tick();
  expect(voice.notice()).toBeUndefined();
  expect(dialog.open).toBe(false);
  await voice.close();
});

it("retries capture only through the explicit notice action", async () => {
  const { voice, button, input } = await previewWith({});
  input.mockClear();
  voice.openNotice(); await tick();
  button("Retry recording")!.click(); await tick();
  expect(input).toHaveBeenCalledExactlyOnceWith("private-owner", 1, { kind: "press" });
  await voice.close();
});

it("does not reserve a video preview while waiting for the camera's first frame", async () => {
  const { voice, host } = await previewWith({ state: "starting", video_preview: true, notice_visible: false });
  expect(host.querySelector(".cmp-voice-panel, .cmp-voice-round")).toBeNull();
  await voice.close();
});

it("opens the microphone recovery for a permission notice", async () => {
  const { voice, dialog } = await previewWith({ notice_permission: true, notice_label: "Microphone access", notice_detail: "Microphone access was denied." });
  voice.openNotice(); await tick();
  expect(dialog.open).toBe(true);
  expect(dialog.querySelector("h2")?.textContent).toBe("Microphone access");
  expect(dialog.querySelector(".confirm-body")?.textContent).toBe("Allow Zerus to use the microphone in System Settings.");
  expect(voice.notice()).toBeUndefined();
  await voice.close();
});
