import type { ActivityItem, ItemAttachment } from "./types";
import type { VoiceClip } from "../../store/voice";

// Recognition text travels as ordinary input. Only collapse the complete,
// length-checked suffix paired with the generated recordings, in order.
// Partial receipts and older clients keep readable text and ordinary files.
export function splitRecordings(item: ActivityItem) {
  if ((item.kind !== "user" && item.kind !== "receipt") || item.bodyTruncated || !item.body || !item.attachments?.length) return;
  const files = item.attachments;
  const start = files.findIndex(file => file.recordingBytes != null);
  if (start < 0 || files.length - start > 5) return;
  const clips: (VoiceClip & { file:ItemAttachment })[] = [];
  const bytes = new TextEncoder().encode(item.body);
  const decoder = new TextDecoder("utf-8", {fatal:true});
  let end = bytes.length;
  try {
    for (let i=files.length-1; i>=start; --i) {
      const file = files[i];
      const video = file.mime === "video/mp4";
      const match = video
        ? /^zerus-video-([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})-([1-9]\d{0,4})-([1-9]\d{2,4})\.mp4$/.exec(file.name)
        : /^zerus-voice-([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})-([1-9]\d{0,4})-([0-9a-f]{32})\.wav$/.exec(file.name);
      if (!match || !file.recordingBytes || !Number.isSafeInteger(file.recordingBytes) || clips.some(clip => clip.id === match[1])) return;
      if (video) {
        if (files.length - start !== 1 || Number(match[3]) > 60000 || file.recordingBytes < 1 || file.recordingBytes > 10 * 1024 * 1024) return;
      } else if (file.mime !== "audio/wav" || file.recordingBytes < 3244 || file.recordingBytes > 3840044) return;
      const label = (video ? "Video " : "Voice ") + (i-start+1) + "\n";
      const from = end - Number(match[2]);
      if (from < label.length || decoder.decode(bytes.subarray(from-label.length,from)) !== label) return;
      const transcript = decoder.decode(bytes.subarray(from,end));
      const waveform = video ? [] : Array.from(match[3]).flatMap(d => [parseInt(d,16)*17,parseInt(d,16)*17]);
      clips.unshift({id:match[1],file,transcript,waveform,duration_ms:video ? Number(match[3]) : Math.floor((file.recordingBytes-44)/32)});
      end = from-label.length;
      if (end || i>start) {
        if (end<2 || bytes[end-1]!==10 || bytes[end-2]!==10) return;
        end-=2;
      }
    }
    return {item:{...item,body:decoder.decode(bytes.subarray(0,end)), attachments:start ? files.slice(0,start) : undefined}, clips};
  } catch { return; }
}
