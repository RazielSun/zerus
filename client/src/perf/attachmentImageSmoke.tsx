import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { OutgoingMessage } from "../ui/sessions/Activity";
import type { ActivityItem } from "../ui/sessions/types";
import "../ui/styles/base.css";
import "../ui/styles/app.css";
import "../ui/styles/detail.css";

const path = `cache/${"a".repeat(64)}/pasted-image.png`;
const internals = {
  convertFileSrc(value: string, protocol: string) {
    return `${protocol}://localhost/${value.split("/").map(encodeURIComponent).join("/")}`;
  },
  invoke(command: string, args: Record<string, unknown>) {
    if (command === "attachment_fetch") return Promise.resolve({ path, name: "pasted-image.png", mime: "image/png", bytes: 87, thumbnail: true, image_size: { width: 160, height: 100 } });
    if (command === "attachment_pin" || command === "attachment_unpin") return Promise.resolve();
    return Promise.reject(new Error(`unexpected ${command}: ${JSON.stringify(args)}`));
  },
};
(window as unknown as { __TAURI_INTERNALS__: typeof internals }).__TAURI_INTERNALS__ = internals;

const file = { name: "pasted-image.png", caption: "[Image #1] pasted-image.png", mime: "image/png", meta: "1 KiB", request_id: "synthetic-image-request", index: 0, image: true, image_size: { width: 160, height: 100 } };
const localFile = { ...file, own: true, preview_path: path };
const [item, setItem] = createSignal<ActivityItem>({ id: "local-synthetic-image", kind: "user", at: "", body: "Synthetic sent PNG", attachments: [localFile] });
const scope = { computer: "", name: "claude/synthetic/activity", conversation_id: "synthetic-conversation", archive_id: null };
const root = document.getElementById("root")!;
const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
const report = (value: unknown) => {
  (window as unknown as { webkit: { messageHandlers: { result: { postMessage(value: string): void } } } }).webkit.messageHandlers.result.postMessage(JSON.stringify(value));
};
async function decoded() {
  const deadline = performance.now() + 10_000;
  while (performance.now() < deadline) {
    const image = root.querySelector<HTMLImageElement>(".att-thumb img");
    if (image?.complete && image.naturalWidth === 160 && image.naturalHeight === 100) return;
    await sleep(30);
  }
  throw new Error(`PNG did not decode through the Activity row: ${root.querySelector(".att-card")?.outerHTML}`);
}

async function run() {
  const dispose = render(() => <OutgoingMessage item={item()} scope={scope} />, root);
  await decoded();
  setItem({ ...item(), attachments: [file] });
  await decoded();
  dispose();
  render(() => <OutgoingMessage item={{ ...item(), attachments: [file] }} scope={scope} />, root);
  await decoded();
  report({ failures: [], sent_image: true, native_echo: true, reopened: true });
}
void run().catch(error => report({ failures: [String(error)] }));
