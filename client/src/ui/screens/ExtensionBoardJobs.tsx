import { Show, createSignal, onCleanup } from "solid-js";
import {
  boardExchange, boardRights, boardUuid, validBoardToken,
  type BoardProvider, type BoardPage, type BoardTask, type BoardBinding,
} from "../../extensions/boards";
import { tr, trNoop } from "../../i18n";
import { TextInput } from "../lib/TextField";

const states = {
  queued: trNoop("Waiting for a worker"), claimed: trNoop("Worker assigned"), running: trNoop("Building"),
  draining: trNoop("Cancelling"), unknown: trNoop("Worker lost contact"), cancelled: trNoop("Cancelled"),
  passed: trNoop("Build succeeded"), failed: trNoop("Build failed"), abandoned: trNoop("Closed without a result"),
};
type Build = {
  id: string; recipe: string; revision: number; state: keyof typeof states; requestId: string;
  task: string; stage: number; attempt: number; sha256: string; digest?: string;
};
type Props = {
  provider: BoardProvider; binding?: BoardBinding; page: BoardPage; row: BoardTask; token?: string;
  locked: boolean; refresh(): void;
};
export function BoardJobs(props: Props) {
  const rights = () => boardRights(props.page, props.row);
  return <Show when={props.row.status === "working" && props.row.stage && props.page.epoch && (rights().lead || rights().work)}>
    <BuildPanel {...props} />
  </Show>;
}

function BuildPanel(props: Props) {
  const [job, setJob] = createSignal<Build | null>();
  const [sha, setSha] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [confirm, setConfirm] = createSignal(false);
  const lead = () => boardRights(props.page, props.row).lead;
  const locked = () => props.locked || busy();
  const canQueue = () => lead() && (job() === null || ["passed", "failed", "cancelled", "abandoned"].includes(job()?.state ?? ""));
  let disposed = false;
  onCleanup(() => { disposed = true; });

  async function send(op: "latest" | "enqueue" | "cancel" | "resolve") {
    if (disposed || locked()) return;
    const { provider, binding, row, page, token } = props;
    const current = job();
    const write = op !== "latest";
    const requestId = write ? crypto.randomUUID() : undefined;
    const fields = {
      action: write ? "job" : "jobs", task: row.task, attempt: row.attempt, stage: row.stage, epoch: page.epoch,
      requestId, revision: write ? page.revision : undefined,
      job: op === "latest" ? { op } : op === "enqueue" ? { op, recipe: "manifest/1", sha256: sha() }
        : { op, id: current?.id, revision: current?.revision },
    };
    setBusy(true);
    setConfirm(false);
    try {
      const reply = await boardExchange(provider, binding, fields, token);
      if (disposed || props.row !== row || page !== props.page || token !== props.token) return;
      if (reply.actor !== page.actor || reply.epoch !== page.epoch || reply.revision !== page.revision) throw "stale";
      const item = reply.job as Build | null;
      if (!write && item === null) { setJob(null); return; }
      if (!item || item.task !== row.task || item.attempt !== row.attempt || item.stage !== row.stage ||
        !boardUuid(item.id) || !boardUuid(item.requestId) || item.recipe !== "manifest/1" || !validBoardToken(item.sha256) ||
        !Object.hasOwn(states, item.state) || !Number.isInteger(item.revision) || item.revision < 1 || item.revision > 5 ||
        (item.state === "passed" && !validBoardToken(item.digest)) ||
        (write && (item.requestId !== requestId || (op === "enqueue"
          ? item.id !== requestId || item.sha256 !== sha() || item.state !== "queued" || item.revision !== 1
          : item.id !== current?.id || item.revision !== current.revision + 1 ||
            (op === "resolve" ? item.state !== "abandoned" : !["cancelled", "draining"].includes(item.state)))))) throw "storage";
      setJob(item);
      setSha("");
    } catch {
      if (!disposed && props.row === row && page === props.page && token === props.token) props.refresh();
    } finally { setBusy(false); }
  }
  return <details class="xb-binding xb-jobs" onToggle={e => { if (e.currentTarget.open) void send("latest"); }}>
    <summary>{tr("Build package")}</summary>
    <div class="xb-form">
      <p>{tr("A worker builds and checks the manifest from an exact draft. This does not publish it.")}</p>
      <Show when={job()}>{item => <>
        <strong role="status">{tr(states[item().state])}</strong>
        <label>{tr("Build ID")}<code>{item().id}</code></label>
        <label>{tr("Draft SHA-256")}<code>{item().sha256}</code></label>
        <Show when={item().digest}>{digest => <label>{tr("Manifest digest")}<code>{digest()}</code></label>}</Show>
        <Show when={lead() && ["queued", "claimed", "running", "unknown"].includes(item().state)}>
          <Show when={item().state === "unknown"}>
            <p>{tr("Check the worker first. Closing this build will not restart it or stop a disconnected worker.")}</p>
          </Show>
          <button type="button" class="btn" disabled={locked()}
            onClick={() => confirm() ? void send(item().state === "unknown" ? "resolve" : "cancel") : setConfirm(true)}>
            {confirm() ? tr("Confirm") : item().state === "unknown" ? tr("Close without a result") : tr("Cancel build")}
          </button>
        </Show>
      </>}</Show>
      <Show when={canQueue()}>
        <label>{tr("New draft SHA-256")}<TextInput class="field" disabled={locked()} maxLength={64}
          value={sha()} onInput={e => setSha(e.currentTarget.value.trim().toLowerCase())} /></label>
        <button type="button" class="btn primary" disabled={locked() || !validBoardToken(sha())}
          onClick={() => void send("enqueue")}>{tr("Queue build")}</button>
      </Show>
      <Show when={job() === null && !lead()}><p>{tr("No builds yet")}</p></Show>
      <button type="button" class="btn ghost" disabled={locked()} onClick={() => void send("latest")}>{tr("Refresh build")}</button>
    </div>
  </details>;
}
