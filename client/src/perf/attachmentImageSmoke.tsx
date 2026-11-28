import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { OutgoingMessage } from "../ui/sessions/Activity";
import type { ActivityItem } from "../ui/sessions/types";
import "../ui/styles/base.css";
import "../ui/styles/app.css";
import "../ui/styles/detail.css";

const path = `cache/${"a".repeat(64)}/pasted-image.png`;
const secondPath = `cache/${"b".repeat(64)}/second-image.png`;
const recordedPath = `cache/${"c".repeat(64)}/recorded-image.png`;
const replacementLocalPath = `cache/${"d".repeat(64)}/second-image.png`;
let holdFetch = false;
let failFetch = false;
let failedReads = 0;
let releaseFetch: (() => void) | undefined;
const internals = {
  convertFileSrc(value: string, protocol: string) {
    return `${protocol}://localhost/${value.split("/").map(encodeURIComponent).join("/")}`;
  },
  invoke(command: string, args: Record<string, unknown>) {
    if (command === "attachment_fetch") {
      const request = (args.file as { request_id?: string }).request_id;
      const selected = request === "synthetic-image-request-b" ? secondPath : recordedPath;
      const answer = { path: selected, name: "pasted-image.png", mime: "image/png", bytes: 87, thumbnail: true, image_size: { width: 160, height: 100 } };
      if (failFetch) {
        failFetch = false;
        failedReads++;
        return Promise.reject(new Error("synthetic receipt read failed"));
      }
      if (!holdFetch) return Promise.resolve(answer);
      holdFetch = false;
      return new Promise<typeof answer>(resolve => { releaseFetch = () => resolve(answer); });
    }
    if (command === "attachment_pin" || command === "attachment_unpin") return Promise.resolve();
    return Promise.reject(new Error(`unexpected ${command}: ${JSON.stringify(args)}`));
  },
};
(window as unknown as { __TAURI_INTERNALS__: typeof internals }).__TAURI_INTERNALS__ = internals;

const file = { name: "pasted-image.png", caption: "[Image #1] pasted-image.png", mime: "image/png", meta: "1 KiB", request_id: "synthetic-image-request", index: 0, image: true, image_size: { width: 160, height: 100 } };
const localFile = { ...file, request_id: "", index: -1, own: true, preview_path: path };
const [item, setItem] = createSignal<ActivityItem>({ id: "local-synthetic-image", kind: "user", at: "", body: "Synthetic sent PNG", attachments: [localFile] });
const scope = { computer: "", name: "claude/synthetic/activity", conversation_id: "synthetic-conversation", archive_id: null };
const root = document.getElementById("root")!;
let stage = "send";
const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
const report = (value: unknown) => {
  (window as unknown as { webkit: { messageHandlers: { result: { postMessage(value: string): void } } } }).webkit.messageHandlers.result.postMessage(JSON.stringify(value));
};
async function decoded(expected = path) {
  const deadline = performance.now() + 10_000;
  while (performance.now() < deadline) {
    const image = [...root.querySelectorAll<HTMLImageElement>(".att-thumb img")].find(node => node.style.display !== "none");
    if (image?.complete && image.naturalWidth === 160 && image.naturalHeight === 100
      && image.getAttribute("src") === internals.convertFileSrc(expected, "zerus-file")) return;
    await sleep(30);
  }
  throw new Error(`PNG did not decode through the Activity row at ${stage}: ${root.querySelector(".att-card")?.outerHTML}`);
}

async function run() {
  const dispose = render(() => <OutgoingMessage item={item()} scope={scope} />, root);
  await decoded();
  const sentCard = root.querySelector(".att-card")!;
  const sentImage = root.querySelector(".att-thumb img")!;
  stage = "unbound to bound receipt";
  const failing = new URLSearchParams(location.search).has("receipt-failure");
  if (failing) failFetch = true; else holdFetch = true;
  setItem({ ...item(), attachments: [{ ...localFile, request_id: file.request_id, index: 0 }] });
  const fetchDeadline = performance.now() + 2000;
  while (!releaseFetch && !failedReads && performance.now() < fetchDeadline) await sleep(10);
  if (failing) {
    if (failedReads !== 1) throw new Error("the receipt read did not fail exactly once");
    await decoded();
    if (root.querySelector(".att-card") !== sentCard || root.querySelector(".att-thumb img") !== sentImage) throw new Error("a failed receipt read replaced the working local image");
    report({ failures: [], sent_image: true, failing_receipt: true });
    return;
  }
  if (!releaseFetch) throw new Error("the bound attachment was not fetched");
  if (root.querySelector(".att-card") !== sentCard || root.querySelector(".att-thumb img") !== sentImage) throw new Error("binding the receipt replaced the working local image");
  releaseFetch();
  releaseFetch = undefined;
  await decoded();
  stage = "native echo";
  setItem({ ...item(), attachments: [file] });
  await decoded();
  if (root.querySelector(".att-card") !== sentCard || root.querySelector(".att-thumb img") !== sentImage) throw new Error("native echo replaced the working attachment DOM");
  dispose();
  root.replaceChildren();
  stage = "reopen";
  render(() => <OutgoingMessage item={item()} scope={scope} />, root);
  await decoded(recordedPath);
  stage = "same-mount replacement";
  const reusedCard = root.querySelector(".att-card")!;
  setItem({ ...item(), attachments: [{ ...file, name: "second-image.png", caption: "[Image #1] second-image.png", request_id: "synthetic-image-request-b" }] });
  await decoded(secondPath);
  if (root.querySelector(".att-card") !== reusedCard) throw new Error("the in-place attachment change replaced its card node");
  setItem({ ...item(), attachments: [{ ...file, name: "second-image.png", caption: "[Image #1] second-image.png", request_id: "synthetic-image-request-b", own: true, preview_path: replacementLocalPath }] });
  await decoded(replacementLocalPath);
  if (root.querySelector(".att-card") !== reusedCard) throw new Error("a new local digest replaced the card node");
  report({ failures: [], sent_image: true, held_receipt: true, native_echo: true, reopened: true, same_mount_replacement: true, local_digest_replacement: true });
}
void run().catch(error => report({ failures: [String(error)] }));
