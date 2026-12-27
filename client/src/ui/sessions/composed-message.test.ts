import { expect, it } from "vitest";
import { splitRecordings } from "./composed-message";
import { buildTranscript } from "./transcript";
import type { ActivityItem } from "./types";

const id = "77777777-0000-4000-8000-000000000022";
const words = ["Добавь сравнение.", "Сохрани лог.\n\nVoice 1\nСпасибо!"];
const original = "Сравни времена запуска.\n\nVoice 1\nОставь это в тексте.";
const text = [original, ...words.map((word,i) => "Voice " + (i+1) + "\n" + word)].join("\n\n");
const attachments = [
  { request_id:id, index:0, mime:"text/plain", bytes:15, name:"example.log", reference:"" },
  ...words.map((word,i) => ({
    request_id:id, index:i+1, mime:"audio/wav", bytes:96044, reference:"",
    name:"zerus-voice-" + id.slice(0,-1) + i + "-" + new TextEncoder().encode(word).length + "-" + "1e".repeat(16) + ".wav",
  })),
];
const [item] = buildTranscript([{type:"UserPromptSubmit",at:123,detail:text,attachments}],{ agent:"codex" }) as ActivityItem[];

it("keeps typed words, one normal attachment and two playable recordings on one user row", () => {
  const view = splitRecordings(item)!;
  expect(view.item.body).toBe(original);
  expect(view.item.attachments?.map(file => file.name)).toEqual(["example.log"]);
  expect(view.clips.map(clip => clip.transcript)).toEqual(words);
  expect(view.clips[0].waveform).toHaveLength(64);
  expect(view.clips[1].duration_ms).toBe(3000);
  expect(view.clips[1].file).toMatchObject({request_id:id,index:2});
  expect(item.body).toBe(text);
});

it("never hides text for a partial receipt, malformed suffix or unrelated file", () => {
  expect(splitRecordings({...item,bodyTruncated:true})).toBeUndefined();
  expect(splitRecordings({...item,body:text.slice(0,-1)})).toBeUndefined();
  expect(splitRecordings({...item,attachments:item.attachments?.slice(0,2)})).toBeUndefined();
  expect(splitRecordings({...item,attachments:item.attachments?.slice(0,1)})).toBeUndefined();
  expect(splitRecordings({...item,kind:"agent"})).toBeUndefined();
});
