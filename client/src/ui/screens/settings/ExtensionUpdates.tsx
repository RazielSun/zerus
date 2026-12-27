import { catalogText } from "../../../extensions/extensionCatalog";
import { SafetyHistory, blockedMessage } from "./ExtensionSafety";
import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, type Accessor } from "solid-js";
import type { CatalogFile } from "../../../extensions/catalogFile";
import {
  packageUpdates, readUpdateChoices, updateChoice, updateChoicesKey, writeUpdateChoice, type Update,
} from "../../../extensions/packageUpdates";
import { packageAttempt } from "../../../extensions/diagnostics";
import { packages } from "../../../extensions/packages";
import { tr, uiLanguage } from "../../../i18n";
import { setSetting, settingsAvailable, text } from "../../../store/settings";
import { Icon } from "../../lib/icons";
import { CatalogPackageAction } from "./ExtensionPackages";
import { diagnosticAdvice } from "./ExtensionDiagnostics";
import { useWithdrawalCheck, WithdrawalNote } from "./CatalogFile";
import { mismatchLabel } from "./PackageCompatibility";
import { permissionLabel } from "./ProfilePackages";
import "../../styles/extension-updates.css";

// No source commands, previews or timers on an ordinary inventory read.
export function usePackageUpdates(file: Accessor<CatalogFile | undefined>) {
  const all = createMemo(() => packageUpdates(packages.snapshot(), file()));
  const choices = createMemo(() => readUpdateChoices(text(updateChoicesKey)));
  const [now, setNow] = createSignal(Date.now());
  createEffect(() => {
    const list = choices();
    if (!list?.some(c => c.until)) return;
    let timer: ReturnType<typeof setTimeout>;
    function expire() {
      clearTimeout(timer);
      const clock = Date.now();
      setNow(clock);
      const next = Math.min(...list!.map(c => c.until).filter(t => t > clock));
      if (Number.isFinite(next)) timer = setTimeout(expire, Math.min(next - clock, 2_147_483_647));
    }
    expire();
    window.addEventListener("focus", expire);
    document.addEventListener("visibilitychange", expire);
    onCleanup(() => {
      clearTimeout(timer);
      window.removeEventListener("focus", expire);
      document.removeEventListener("visibilitychange", expire);
    });
  });
  const choice = (item: Update) => updateChoice(item, choices() ?? [], now());
  const ready = createMemo(() => all().filter(item => !item.reason && !choice(item)));
  const later = createMemo(() => all().filter(item => !!choice(item)));
  const blocked = createMemo(() => all().filter(item => !!item.reason));
  return { all, choices, choice, ready, later, blocked };
}

function reason(item: Update) {
  switch (item.reason) {
    case "safety": return blockedMessage();
    case "api": return mismatchLabel(item.unavailable);
    case "sequence": return tr("Use a signed edition higher than %1.", item.current.publisherSequence!);
    case "unsigned-local": return tr("A signed offer cannot replace an unsigned local copy.");
    case "unsigned-offer": return tr("This package requires a signed catalog with its saved publisher key.");
    case "key": return tr("The signing key differs from the installed package. Check the original source.");
    case "handover": return tr("A key change requires a package signed with the original key.");
    case "conflict": return tr("The version is the same but its contents differ. Ask for a newer version.");
  }
}

function origin(source?: CatalogFile) {
  if (!source) return tr("Included with Zerus");
  if (source.managedAddress) return source.managedAddress;
  if (source.repository) return tr("Local test repository");
  if (source.release) return tr("GitHub example catalog");
  return source.publisherKey ? tr("Signed catalog") : tr("Unsigned catalog");
}

type Props = {
  updates: ReturnType<typeof usePackageUpdates>;
  file?: CatalogFile;
  claimReview(): () => boolean;
  manage(id: string): void;
  repositoryFailed(error: string): void;
  browse(): void;
  sources(): void;
};

export function ExtensionUpdates(props: Props) {
  const { all, choices, choice, ready, blocked, later } = props.updates;
  const [saving, setSaving] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  const [reset, setReset] = createSignal(false);
  // A reset confirmation belongs only to the unreadable value on display.
  createEffect(on(() => text(updateChoicesKey), () => setReset(false)));
  const withdrawn = useWithdrawalCheck();
  const warnings = createMemo(() => packages.snapshot()?.packages.filter(item =>
    withdrawn(item) || (item.previous && withdrawn(item.previous, item.publisherKey, item.publisherSequence))) ?? []);
  const available = () => settingsAvailable() && !saving() && !packages.saving();
  const canChoose = () => available() && !!choices();
  async function decide(item: Update, action: "later" | "skip" | "restore") {
    if (!canChoose() || !all().includes(item)) return;
    const value = writeUpdateChoice(choices()!, item, action, Date.now());
    if (value === undefined) return;
    await saveChoices(value);
  }
  async function saveChoices(value: string) {
    if (!available() || (reset() && choices())) return;
    props.claimReview();
    setSaving(true);
    setFailed(false);
    try {
      if (!await setSetting(updateChoicesKey, value)) setFailed(true);
    } catch { setFailed(true); }
    finally { setReset(false); setSaving(false); }
  }
  function card(item: Update) {
    const id = item.current.manifest.id;
    const title = item.entry && "kind" in item.entry ? catalogText(item.entry, "title") : id;
    return <article class="eu-card ec-card" tabindex="-1" data-update={id}>
      <header>
        <div><h4><bdi>{title}</bdi></h4>
          <p><bdi>{origin(item.source)}</bdi></p>
        </div>
        <div class="eu-versions" dir="ltr">
          <span>{item.current.manifest.version}</span>
          <Icon name="arrow-right" size={14} /><strong>{item.version}</strong>
        </div>
      </header>
      <Show when={item.entry && !("kind" in item.entry) && item.entry.edition?.nextKey}>
        <p class="eu-warning">{tr("This update changes the publisher key. Review both keys.")}</p>
      </Show>
      <Show when={item.entry && item}>{change => <div class="eu-access">
        <Show when={!change().added.length && !change().removed.length}>
          <span>{tr("No change to permissions")}</span>
        </Show>
        <For each={change().added}>{p => <span class="eu-warning">{tr("New access — %1", permissionLabel(p))}</span>}</For>
        <For each={change().removed}>{p => <span>{tr("No longer needed — %1", permissionLabel(p))}</span>}</For>
      </div>}</Show>
      <Show when={reason(item)}>{message => <p class="eu-warning">{message()}</p>}</Show>
      <Show when={choice(item)}>{saved => <p>{saved().until ?
        tr("Postponed until %1", new Date(saved().until).toLocaleString(uiLanguage())) : tr("Skipped this version")}</p>}</Show>
      <footer>
        <Show when={choice(item)} fallback={
          <Show when={!item.reason && item.entry}>{entry =>
            <CatalogPackageAction entry={entry()} catalog={item.source} claimReview={props.claimReview}
              repositoryFailed={props.repositoryFailed} />
          }</Show>
        }>
          <button type="button" class="btn small" disabled={!canChoose()} onClick={() => void decide(item, "restore")}>
            {tr("Show update again")}
          </button>
        </Show>
        <Show when={!item.reason && !item.withdrawn && !choice(item)}>
          <button type="button" class="btn small" disabled={!canChoose()} onClick={() => void decide(item, "later")}>
            {tr("Remind me tomorrow")}
          </button>
          <button type="button" class="btn small" disabled={!canChoose()} onClick={() => void decide(item, "skip")}>
            {tr("Skip this version")}
          </button>
        </Show>
        <button type="button" class="btn small" onClick={() => props.manage(id)}>{tr("Manage")}</button>
      </footer>
    </article>;
  }
  return <section class="eu-panel" aria-label={tr("Package updates")}>
    <header>
      <div>
        <h3>{tr("Package updates")}</h3>
        <p>{props.file ? tr("Comparing installed packages with the open catalog and the packages included with Zerus.") :
          tr("Showing updates included with Zerus. Open a catalog to compare other packages.")}</p>
      </div>
      <div class="eu-links">
        <button type="button" class="btn small" onClick={props.browse}>{tr("Catalog")}</button>
        <button type="button" class="btn small" onClick={props.sources}>{tr("Sources")}</button>
      </div>
    </header>
    <Show when={packages.supported()} fallback={<p>{tr("Open the desktop app to manage local packages.")}</p>}>
      <Show when={diagnosticAdvice(packageAttempt.issue())}>{message =>
        <p role="alert"><strong>{tr("Last package change")}</strong> {message()}</p>
      }</Show>
      <Show when={packages.snapshot()} fallback={<p role="status">{packages.failed() ? tr("Package list unavailable") : tr("Reading local details…")}</p>}>
        <Show when={saving()}><p role="status">{tr("Saving…")}</p></Show>
        <Show when={!choices() && settingsAvailable()}>
          <p role="alert">{tr("Could not read the list of postponed and skipped updates. All offers are visible.")}</p>
          <div class="eu-links">
            <Show when={reset()} fallback={
              <button type="button" class="btn small" disabled={!available()} onClick={() => setReset(true)}>
                {tr("Reset update choices…")}
              </button>
            }>
              <p>{tr("Forget all reminders and skipped versions on this computer? Installed packages will stay as they are.")}</p>
              <button type="button" class="btn small" disabled={!available()} onClick={() => setReset(false)}>{tr("Cancel")}</button>
              <button type="button" class="btn small danger" disabled={!available()} onClick={() => void saveChoices("")}>{tr("Reset update choices")}</button>
            </Show>
          </div>
        </Show>
        <Show when={failed() || !settingsAvailable()}>
          <p role="alert">{tr("Could not save your update choices. All package checks still apply.")}</p>
        </Show>
        <SafetyHistory manage={props.manage} />
        <Show when={warnings().length}>
          <h4>{tr("Withdrawn versions on this computer")}</h4>
          <For each={warnings()}>{item =>
            <article class="eu-card">
              <header><h4><bdi>{item.manifest.id}</bdi></h4>
                <button type="button" class="btn small" onClick={() => props.manage(item.manifest.id)}>{tr("Manage")}</button>
              </header>
              <WithdrawalNote item={item} />
              <Show when={item.previous}>{copy =>
                <WithdrawalNote item={copy()} rollback publisherKey={item.publisherKey} publisherSequence={item.publisherSequence} />
              }</Show>
            </article>
          }</For>
        </Show>
        <Show when={!all().length}>
          <div class="eu-empty" role="status"><Icon name="box" size={22} />
            <strong>{packages.snapshot()?.packages.length ? tr("No updates in these catalogs") : tr("No local packages installed")}</strong>
            <p>{tr("Zerus checks a repository only when you open it or confirm a package change.")}</p>
          </div>
        </Show>
        <div aria-live="polite">
          <Show when={ready().length}><h4>{tr("Ready to review (%1)", ready().length)}</h4></Show>
          <Show when={blocked().length}><p>{tr("Unavailable updates (%1)", blocked().length)}</p></Show>
        </div>
        <Show when={ready().length}>
          <p>{tr("Updates stay disabled until you enable them again. Cancel to keep your current version.")}</p>
          <For each={ready()}>{card}</For>
        </Show>
        <Show when={blocked().length}>
          <h4>{tr("Why some updates are unavailable")}</h4>
          <For each={blocked()}>{card}</For>
        </Show>
        <Show when={later().length}>
          <h4>{tr("Postponed and skipped (%1)", later().length)}</h4>
          <For each={later()}>{card}</For>
        </Show>
      </Show>
    </Show>
  </section>;
}
