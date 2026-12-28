import { createSignal, Show } from "solid-js";
import { render } from "solid-js/web";
import { ServicePreview } from "./ServicePreview";
import { snapshots, type Snapshot } from "./snapshots";
import "./preview.css";

// This Vite entry has no application store, IPC or approval controls.
function Lab() {
  const [frames, setFrames] = createSignal<Snapshot[]>([]);
  const [index, setIndex] = createSignal(0);
  const [action, setAction] = createSignal("");
  const [error, setError] = createSignal("");
  const frame = () => frames()[index()];
  let choice = 0;
  let input!: HTMLInputElement;

  function select(index: number) {
    setIndex(index);
    setAction("");
  }

  async function load(file?: File) {
    const current = ++choice;
    setError("");
    setFrames([]);
    select(0);
    try {
      if (!file) throw new Error("Open a single JSON file.");
      const next = await snapshots(file);
      if (current === choice) {
        select(next.length - 1);
        setFrames(next);
      }
    } catch (reason) {
      if (current === choice) setError(reason instanceof Error ? reason.message : "Could not read the file.");
    }
  }

  return <main onDragOver={event => event.preventDefault()} onDrop={event => {
    event.preventDefault();
    const files = event.dataTransfer?.files;
    void load(files?.length === 1 ? files[0] : undefined);
  }}>
    <header>
      <img src="/zerus-64.png" width="32" height="32" alt="Zerus" />
      <h1>Extension preview</h1>
      <input ref={input} hidden type="file" accept=".json,application/json" onChange={() => {
        if (input.files?.length) void load(input.files[0]);
        input.value = "";
      }} />
      <button type="button" onClick={() => input.click()}>Open JSON</button>
    </header>
    <Show when={error()}><p role="alert">{error()}</p></Show>
    <Show when={frame()} fallback={<section class="empty">
      <h2>Drop a snapshot here</h2>
      <p>Open a local service export to compare both views. Use a JSON array to step through changes.</p>
    </section>}>
      <nav aria-label="Snapshot history">
        <div aria-live="polite">
          <span>Snapshot {index() + 1} of {frames().length}</span>
          <h2>Revision {frame().revision}</h2>
        </div>
        <Show when={frames().length > 1}>
          <button type="button" disabled={index() === 0} onClick={() => select(index() - 1)}>Previous</button>
          <input type="range" min="1" max={frames().length} value={index() + 1} aria-label="Snapshot"
            onInput={event => select(event.currentTarget.valueAsNumber - 1)} />
          <button type="button" disabled={index() + 1 === frames().length} onClick={() => select(index() + 1)}>Next</button>
        </Show>
      </nav>
      <ServicePreview snapshot={frame()} onAction={(revision, id) => setAction(JSON.stringify({ revision, id }))} />
      <output aria-live="polite">
        <Show when={action()} fallback="Actions only preview their request. Nothing is sent.">
          Preview only <code>{action()}</code>
        </Show>
      </output>
    </Show>
  </main>;
}

render(Lab, document.getElementById("preview")!);
