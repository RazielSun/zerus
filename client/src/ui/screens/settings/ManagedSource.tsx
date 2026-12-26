import { Show, batch, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { SavedRepository } from "../../../extensions/catalogFile";
import {
  applyManaged, checkManaged, forgetManaged, managedStatus, validFingerprint,
  type ManagedConfig, type ManagedReview, type ManagedStatus,
} from "../../../extensions/managedSource";
import { tr, uiLanguage } from "../../../i18n";
import { Icon } from "../../lib/icons";
import { TextInput } from "../../lib/TextField";
import { PublisherKey, SourceFingerprint, repositoryError } from "./CatalogFile";
import { CheckHistory } from "./ExtensionSources";
import "../../styles/managed-source.css";

export function managedSourceError(reason: unknown) {
  switch (reason) {
    case "configuration": return tr("Check both source files and their private access permissions, then reload the settings.");
    case "storage": return tr("Cannot verify the saved source history. Keep the files and restore the complete profile from a trusted current backup.");
    case "changed": return tr("The source, fingerprint or edition did not match. Check the latest details with your operator.");
    case "clock": return tr("The computer clock conflicts with the last check. Correct the time and try again.");
    case "metadata": return tr("Could not verify the repository history. Check the clock and ask the operator about missing key changes.");
    case "publisher": case "delegation": case "download": case "limits": case "busy": case "expired":
      return repositoryError(reason);
    default: return tr("Could not contact the HTTPS mirror. Check the connection and the mirror settings.");
  }
}

function Setup() {
  return <details>
    <summary>{tr("How to set up a source")}</summary>
    <p>{tr("Ask your operator for both files. Save them privately in this folder on this computer.")}</p>
    <code dir="ltr">~/.config/hgs/extension-source/</code>
    <ul>
      <li><code>trust.json</code> — {tr("Root keys, publisher and starting edition")}</li>
      <li><code>mirror.json</code> — {tr("HTTPS server and connection settings")}</li>
    </ul>
    <p>{tr("Get the SHA-256 of the exact trust.json file directly from the operator over a separate trusted channel. Reload the settings to continue.")}</p>
  </details>;
}

function Trust(props: { config: ManagedConfig }) {
  return <>
    <div class="ec-key">{tr("Root SHA-256")}<code dir="ltr">{props.config.rootSha256}</code></div>
    <PublisherKey value={props.config.publisherKey} />
  </>;
}

type Props = {
  hasFile: boolean;
  open(config: ManagedConfig, saved: SavedRepository): Promise<void>;
  changed?(): void;
  loaded?(info: ManagedStatus): void;
};

export function ManagedSource(props: Props) {
  const [status, setStatus] = createSignal<ManagedStatus>();
  const [busy, setBusy] = createSignal<"read" | "check" | "write" | "open">();
  const [error, setError] = createSignal<string>();
  const [mode, setMode] = createSignal<"entry" | "review" | "forget">();
  const [pin, setPin] = createSignal("");
  const [offer, setOffer] = createSignal<ManagedReview>();
  const [expired, setExpired] = createSignal(false);
  const config = () => status()?.config;
  const saved = () => status()?.saved;
  let serial = 0;
  let card!: HTMLElement;
  onCleanup(() => { ++serial; });
  onMount(() => void reload());

  // The setup deadline applies only when accepting an anchor. After enrollment
  // fresh repository metadata, including the signed edition, governs each open.
  createEffect(() => {
    const current = config();
    if (!current || current.matches) return setExpired(false);
    const deadline = current.validUntil * 1000;
    let timer: ReturnType<typeof setTimeout>;
    function update() {
      clearTimeout(timer);
      const left = deadline - Date.now();
      setExpired(left <= 0);
      if (left > 0) timer = setTimeout(update, Math.min(2_147_483_647, left));
    }
    update();
    window.addEventListener("focus", update);
    document.addEventListener("visibilitychange", update);
    onCleanup(() => {
      clearTimeout(timer);
      window.removeEventListener("focus", update);
      document.removeEventListener("visibilitychange", update);
    });
  });

  function focus(selector: string) {
    queueMicrotask(() => { if (card.isConnected) card.querySelector<HTMLElement>(selector)?.focus(); });
  }
  function reset() {
    setMode(undefined);
    setPin("");
    setOffer(undefined);
  }
  async function reload(failure?: string) {
    const request = ++serial;
    batch(() => { reset(); setBusy("read"); setStatus(undefined); setError(failure); });
    try {
      const result = await managedStatus();
      if (request === serial) {
        props.loaded?.(result);
        setStatus(result);
      }
    } catch (reason) {
      if (request === serial) setError(managedSourceError(reason));
    } finally {
      if (request === serial) setBusy(undefined);
    }
  }
  function cancel() {
    if (busy() && busy() !== "check") return;
    ++serial;
    batch(() => { reset(); setBusy(undefined); });
    focus(".ms-actions button");
  }
  async function run(kind: "check" | "write" | "open", action: () => Promise<ManagedReview | void>) {
    if (busy()) return;
    const request = ++serial;
    setError(undefined);
    setBusy(kind);
    try {
      if (kind === "write") props.changed?.();
      const result = await action();
      if (request !== serial) return;
      if (result && kind === "check") {
        batch(() => { setOffer(result); setMode("review"); setBusy(undefined); });
        focus(".ms-confirm");
        return;
      }
    } catch (reason) {
      if (request !== serial) return;
      setError(managedSourceError(reason));
    }
    // Unknown write outcomes require a fresh local read and new consent.
    // Neither failed requests nor writes are automatically replayed.
    await reload(error());
    if (!busy()) focus("h4");
  }
  function enroll() {
    if (busy()) return;
    setMode("entry");
    focus("input");
  }
  function check() {
    const info = status();
    if (info && mode() === "entry") void run("check", () => checkManaged(info, pin()));
  }
  function confirm() {
    const info = status(), review = offer();
    if (mode() === "review" && info && review)
      void run("write", async () => { await applyManaged(info, pin(), review); });
    if (mode() === "forget" && info?.saved)
      void run("write", () => forgetManaged(info.saved!));
  }
  const advancing = () => !saved() || (config()?.sequence ?? 0) > saved()!.lastAccepted;
  return <article class="ms-source" ref={card} aria-busy={!!busy()}>
    <header>
      <span class="es-icon"><Icon name="network" size={18} /></span>
      <div>
        <h4 tabindex="-1">{tr("HTTPS repository")}</h4>
        <Show when={config()} keyed fallback={<p>{tr("One source supplied by your operator per profile.")}</p>}>{c =>
          <p><bdi dir="ltr">{c.namespace}</bdi> — <bdi dir="ltr">{c.address}</bdi></p>
        }</Show>
      </div>
      <button type="button" class="btn small" disabled={!!busy()} onClick={() => void reload()}>
        <Icon name="refresh-cw" size={14} />{tr("Reload source settings")}
      </button>
    </header>
    <div class="es-state">
      <Show when={busy()}>{kind =>
        <p role="status">{kind() === "read" ? tr("Reading local details…") :
          kind() === "write" ? tr("Saving…") : tr("Checking repository…")}</p>
      }</Show>
      <Show when={error()}>{message => <p role="alert">{tr("Last attempt failed. %1", message())}</p>}</Show>
      <Show when={status()} keyed>{info => <>
        <Show when={info.issue && managedSourceError(info.issue) !== error() && info.issue}>
          {issue => <p role="alert">{managedSourceError(issue())}</p>}
        </Show>
        <Show when={expired() && !info.issue}>
          <p role="alert">{tr("The setup period has ended. Ask your operator for a current trust file and fingerprint.")}</p>
        </Show>
        <Show when={info.saved} keyed>{current => <>
          <strong>{tr("Last accepted edition %1", current.lastAccepted)}</strong>
          <Show when={info.checked} keyed fallback={<p>{tr("No check time is available for this saved state.")}</p>}>
            {check => <CheckHistory check={check} />}
          </Show>
          <Show when={info.cached}>
            <p>{tr("A local copy is available for reference. Installing or updating requires a fresh check.")}</p>
          </Show>
          <Show when={!mode()}>
            <details>
              <summary>{tr("Source and verification details")}</summary>
              <SourceFingerprint value={current.source} saved />
              <Show when={info.config?.matches && info.config} keyed>{config => <Trust config={config} />}</Show>
              <Show when={info.checked}>{check =>
                <div class="ec-key">{tr("Catalog SHA-256")}<code dir="ltr">{check().digest}</code></div>
              }</Show>
            </details>
          </Show>
        </>}</Show>
        <Show when={!info.config}><Setup /></Show>
        <Show when={info.config?.matches === false}>
          <p class="es-warning">{advancing()
            ? tr("The trust file differs from the saved source. Only replace it after independent verification.")
            : tr("Replacement requires a newer edition than the last accepted one.")}</p>
        </Show>
        <Show when={!mode()} fallback={
          <div class="ms-confirm" tabindex="-1">
            <Show when={mode() === "forget" && info.saved} keyed>{current => <>
              <SourceFingerprint value={current.source} saved />
              <p class="es-warning">{tr("Forgetting removes verification history and rollback protection for this source. Installed packages and their publisher keys stay on this computer.")}</p>
            </>}</Show>
            <Show when={mode() !== "forget" && info.config} keyed>{c => <>
              <strong>{tr("Edition %1", c.sequence)}</strong>
              <p>{tr("Complete setup before %1.", new Date(c.validUntil * 1000).toLocaleString(uiLanguage()))}</p>
              <Show when={offer()} fallback={<>
                <p>{tr("Enter the SHA-256 of trust.json from your operator. Get it independently of the mirror. Use 64 lowercase hexadecimal characters.")}</p>
                <TextInput class="field mono" type="text" dir="ltr" spellcheck={false} autocomplete="off"
                  aria-label={tr("Trust file fingerprint")} disabled={!!busy()} value={pin()}
                  aria-invalid={!!pin() && !validFingerprint(pin())}
                  onInput={event => {
                    if (event.currentTarget.value.length > 128) event.currentTarget.value = "";
                    setPin(event.currentTarget.value);
                  }} />
              </>}>{review => <>
                <p>{tr("Confirm the namespace and signing details with your operator.")}</p>
                <div class="ec-key">{tr("Namespace")}<code dir="ltr">{c.namespace}</code></div>
                <SourceFingerprint value={review().source} saved={false} />
                <Trust config={c} />
                <div class="ec-key">{tr("Catalog SHA-256")}<code dir="ltr">{review().digest}</code></div>
                <Show when={info.saved} keyed>{current => <>
                  <SourceFingerprint value={current.source} saved />
                  <p class="es-warning">{tr("Replacement ends the old verification history. Installed packages keep their original publisher keys.")}</p>
                </>}</Show>
              </>}</Show>
            </>}</Show>
            <footer>
              <Show when={mode() === "entry"} fallback={
                <button type="button" class="btn small" classList={{ danger: !!info.saved, primary: !info.saved }}
                  disabled={!!busy() || (mode() === "review" && expired())} onClick={confirm}>
                  {mode() === "forget" ? tr("Forget HTTPS source") : info.saved ? tr("Replace source") : tr("Connect source")}
                </button>
              }>
                <button type="button" class="btn small primary" disabled={!!busy() || expired() || !validFingerprint(pin()) || pin() === info.saved?.source}
                  onClick={check}>{tr("Check source")}</button>
              </Show>
              <button type="button" class="btn small" disabled={busy() === "write"} onClick={cancel}>{tr("Cancel")}</button>
            </footer>
          </div>
        }>
          <footer class="ms-actions">
            <Show when={!info.issue && !expired() && info.config} keyed>{c =>
              <Show when={c.matches && info.saved} keyed fallback={
                <Show when={advancing()}>
                  <button type="button" class="btn small" disabled={!!busy()} onClick={enroll}>
                    {info.saved ? tr("Review replacement…") : tr("Connect source…")}
                  </button>
                </Show>
              }>{current =>
                <button type="button" class="btn small primary" disabled={!!busy()}
                  onClick={() => void run("open", () => props.open(c, current))}>
                  {props.hasFile ? tr("Replace open catalog…") : tr("Open HTTPS catalog")}
                </button>
              }</Show>
            }</Show>
            <Show when={info.saved && info.issue !== "storage"}>
              <button type="button" class="btn small" disabled={!!busy()}
                onClick={() => { setMode("forget"); focus(".ms-confirm"); }}>{tr("Forget HTTPS source…")}</button>
            </Show>
          </footer>
        </Show>
      </>}</Show>
    </div>
  </article>;
}
